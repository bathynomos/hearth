//! What the program does for one connection of the shell.

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use anyhow::Context as _;

use crate::archive::Archive;
use crate::http::Site;
use crate::network::Home;
use crate::{Answer, Request, page};

/// How long the page can be opened.
const OPEN: Duration = Duration::from_mins(10);

/// How long the shell may take to say what it wants, which it does at once.
const PATIENCE: Duration = Duration::from_secs(10);

/// How long a network may take to give an IPv4 address after one of IPv6, with which the
/// console is already connected.
const ADDRESS_WAIT: Duration = Duration::from_secs(10);

/// The longest request: a few sentences, and the names that the shell knows, those of
/// a large library among them.
const MAX_REQUEST: u64 = 4 << 20;

/// Writes the file, then offers it on the network until the shell leaves `link` or the time
/// is over.
pub fn serve(mut link: UnixStream) -> anyhow::Result<()> {
    link.set_read_timeout(Some(PATIENCE))?;
    link.set_write_timeout(Some(PATIENCE))?;
    let request = read_request(&link).context("the request of the shell")?;
    let Some(home) = Home::wait(ADDRESS_WAIT)? else {
        tracing::warn!("no address of a home network");
        return answer(&mut link, &Answer::NoNetwork);
    };
    let archive = Archive::of_the_console(Path::new("/"), &request.names)?;
    tracing::info!(bytes = archive.content.len(), "the logs are ready");

    let listener = TcpListener::bind((home.address, 0)).context("cannot listen")?;
    let site = Site::new(
        home,
        listener.local_addr()?.port(),
        page::page(&request.words, &archive.name),
        archive.name,
        archive.content,
    )?;
    let opened = Answer::Opened(site.address());
    site.open(listener)?;
    answer(&mut link, &opened)?;
    wait(&mut link, OPEN)
}

fn answer(link: &mut UnixStream, answer: &Answer) -> anyhow::Result<()> {
    let mut line = serde_json::to_vec(answer)?;
    line.push(b'\n');
    link.write_all(&line).context("cannot answer the shell")
}

fn read_request(link: &UnixStream) -> anyhow::Result<Request> {
    let mut line = String::new();
    BufReader::new(link.take(MAX_REQUEST)).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

/// Waits until the shell leaves, which has nothing more to say, or `limit` is over.
fn wait(link: &mut UnixStream, limit: Duration) -> anyhow::Result<()> {
    link.set_read_timeout(Some(limit))?;
    match link.read(&mut [0]) {
        Ok(_) => tracing::info!("the shell needs the logs no more"),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
            tracing::info!("the time to take the logs is over");
        }
        Err(error) => return Err(error).context("the link to the shell"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::net::Shutdown;
    use std::time::Instant;

    use super::*;
    use crate::Words;

    #[test]
    fn the_wait_ends_with_the_shell_or_with_the_time() -> anyhow::Result<()> {
        let (mut link, shell) = UnixStream::pair()?;
        let begin = Instant::now();
        wait(&mut link, Duration::from_millis(50))?;
        assert!(begin.elapsed() >= Duration::from_millis(50));
        drop(shell);
        wait(&mut link, OPEN)?;
        assert!(begin.elapsed() < OPEN);
        Ok(())
    }

    #[test]
    fn a_request_is_one_line() -> anyhow::Result<()> {
        let request = Request {
            words: Words {
                language: "en".to_owned(),
                title: "Title".to_owned(),
                sentence: "Sentence.".to_owned(),
                button: "Button".to_owned(),
            },
            names: vec!["Two\nlines".to_owned()],
        };
        let (link, mut shell) = UnixStream::pair()?;
        shell.write_all(&request.to_line()?)?;
        assert_eq!(read_request(&link)?, request);
        shell.write_all(b"nothing")?;
        shell.shutdown(Shutdown::Both)?;
        assert!(read_request(&link).is_err());
        Ok(())
    }
}
