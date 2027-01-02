//! Answers the phone: one page and one file, at addresses that begin with a word that only
//! the code on the screen tells. Anything else gets the same error, which says nothing.

use std::io::{self, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;

use crate::network::Home;

/// The longest request that is read. Those of a browser take a tenth of it.
const MAX_REQUEST: usize = 8 << 10;
const MAX_HEADERS: usize = 64;

/// How long a request may take to arrive whole, and the phone to take the next bytes.
const PATIENCE: Duration = Duration::from_secs(10);

/// Connections that are served at once. A browser opens some that it does not use.
const WORKERS: usize = 8;

/// Of the word that only the code tells.
const TOKEN_BYTES: usize = 16;

const REFUSAL: &[u8] = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// What is served, and where.
pub struct Site {
    home: Home,
    host: String,
    token: String,
    page: String,
    file_name: String,
    file: Vec<u8>,
    patience: Duration,
}

/// What a request asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Asked {
    Page,
    File,
}

impl Site {
    pub fn new(
        home: Home,
        port: u16,
        page: String,
        file_name: String,
        file: Vec<u8>,
    ) -> io::Result<Self> {
        let mut token = [0; TOKEN_BYTES];
        getrandom::fill(&mut token)?;
        Ok(Self {
            home,
            host: format!("{}:{port}", home.address),
            token: BASE64_URL_SAFE_NO_PAD.encode(token),
            page,
            file_name,
            file,
            patience: PATIENCE,
        })
    }

    /// The address of the page.
    pub fn address(&self) -> String {
        format!("http://{}/{}/", self.host, self.token)
    }

    /// Answers whoever connects to `listener`, until the program ends.
    pub fn open(self, listener: TcpListener) -> io::Result<()> {
        let site = Arc::new(self);
        let listener = Arc::new(listener);
        for _ in 0..WORKERS {
            let (site, listener) = (Arc::clone(&site), Arc::clone(&listener));
            thread::Builder::new()
                .name("phone".to_owned())
                .spawn(move || {
                    loop {
                        if let Err(error) = site.serve(&listener) {
                            tracing::debug!(%error, "a connection ended early");
                        }
                    }
                })?;
        }
        Ok(())
    }

    fn serve(&self, listener: &TcpListener) -> io::Result<()> {
        let (mut link, peer) = listener.accept()?;
        if !self.home.holds(peer.ip()) {
            tracing::warn!("refused a device of another network");
            return Ok(());
        }
        link.set_write_timeout(Some(self.patience))?;
        match self.read(&mut link)? {
            None => link.write_all(REFUSAL)?,
            Some(Asked::Page) => send(
                &mut link,
                "text/html; charset=utf-8",
                "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; \
                 font-src data:\r\n",
                self.page.as_bytes(),
            )?,
            Some(Asked::File) => {
                let name = format!(
                    "Content-Disposition: attachment; filename=\"{}\"\r\n",
                    self.file_name
                );
                send(&mut link, "application/zip", &name, &self.file)?;
                tracing::info!("a phone took the logs");
            }
        }
        link.shutdown(Shutdown::Write)?;
        self.let_go(&mut link)
    }

    /// Reads a request, and returns what it asks for; `None` for anything that is not served.
    fn read(&self, link: &mut TcpStream) -> io::Result<Option<Asked>> {
        let deadline = Instant::now() + self.patience;
        let mut request = Vec::new();
        let mut part = [0; 1024];
        while request.len() < MAX_REQUEST {
            let read = read_before(link, &mut part, deadline)?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            request.extend_from_slice(&part[..read]);
            let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
            let mut parsed = httparse::Request::new(&mut headers);
            match parsed.parse(&request) {
                Ok(httparse::Status::Complete(_)) => return Ok(self.asked(&parsed)),
                Ok(httparse::Status::Partial) => {}
                Err(_) => return Ok(None),
            }
        }
        Ok(None)
    }

    fn asked(&self, request: &httparse::Request<'_, '_>) -> Option<Asked> {
        let mut hosts = request
            .headers
            .iter()
            .filter(|header| header.name.eq_ignore_ascii_case("host"));
        let host = hosts.next()?;
        // A page of another site that the phone has open could reach the console by a name.
        if host.value != self.host.as_bytes() || hosts.next().is_some() {
            return None;
        }
        let (token, name) = request.path?.strip_prefix('/')?.split_once('/')?;
        if request.method != Some("GET") || !is_same(token.as_bytes(), self.token.as_bytes()) {
            return None;
        }
        match name {
            "" => Some(Asked::Page),
            name if name == self.file_name => Some(Asked::File),
            _ => None,
        }
    }

    /// Waits for the phone to close: closing on what it still sends would make it drop the
    /// answer.
    fn let_go(&self, link: &mut TcpStream) -> io::Result<()> {
        let deadline = Instant::now() + self.patience;
        let mut rest = [0; 1024];
        while read_before(link, &mut rest, deadline)? > 0 {}
        Ok(())
    }
}

fn read_before(link: &mut TcpStream, part: &mut [u8], deadline: Instant) -> io::Result<usize> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    link.set_read_timeout(Some(left))?;
    link.read(part)
}

fn send(link: &mut TcpStream, kind: &str, header: &str, body: &[u8]) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{header}\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    link.write_all(head.as_bytes())?;
    link.write_all(body)
}

/// Compares in a time that does not tell how much is right.
fn is_same(one: &[u8], other: &[u8]) -> bool {
    one.len() == other.len()
        && one
            .iter()
            .zip(other)
            .fold(0, |difference, (one, other)| difference | (one ^ other))
            == 0
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use super::*;

    const FILE: &[u8] = b"the logs";

    struct Served {
        address: SocketAddr,
        host: String,
        token: String,
    }

    /// Serves from `home`, which the tests reach over the loopback.
    fn serve(home: Home) -> io::Result<Served> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let mut site = Site::new(
            home,
            address.port(),
            "the page".to_owned(),
            "logs.zip".to_owned(),
            FILE.to_vec(),
        )?;
        site.patience = Duration::from_millis(300);
        let served = Served {
            address,
            host: site.host.clone(),
            token: site.token.clone(),
        };
        site.open(listener)?;
        Ok(served)
    }

    fn at_home() -> io::Result<Served> {
        serve(Home::new(Ipv4Addr::LOCALHOST, 8))
    }

    impl Served {
        fn ask(&self, request: &[u8]) -> io::Result<String> {
            let mut link = TcpStream::connect(self.address)?;
            link.write_all(request)?;
            let mut answer = String::new();
            link.read_to_string(&mut answer)?;
            Ok(answer)
        }

        fn get(&self, path: &str) -> io::Result<String> {
            let host = &self.host;
            self.ask(format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes())
        }
    }

    fn is_refusal(answer: &str) -> bool {
        answer.as_bytes() == REFUSAL
    }

    #[test]
    fn a_phone_gets_the_page_then_the_file() -> io::Result<()> {
        let served = at_home()?;
        let page = served.get(&format!("/{}/", served.token))?;
        assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
        assert!(page.ends_with("\r\n\r\nthe page"), "{page}");
        let file = served.get(&format!("/{}/logs.zip", served.token))?;
        assert!(file.contains("filename=\"logs.zip\""), "{file}");
        assert!(file.contains("Content-Length: 8\r\n"), "{file}");
        assert!(file.ends_with("\r\n\r\nthe logs"), "{file}");
        Ok(())
    }

    #[test]
    fn anything_else_gets_the_same_error() -> io::Result<()> {
        let served = at_home()?;
        let Served { host, token, .. } = &served;
        let other = token.chars().rev().collect::<String>();
        for path in [
            "/".to_owned(),
            format!("/{token}"),
            format!("/{other}/"),
            format!("/{}/", &token[1..]),
            format!("/{token}/other.zip"),
            format!("/{token}/../logs.zip"),
            format!("http://{host}/{token}/"),
        ] {
            assert!(is_refusal(&served.get(&path)?), "{path}");
        }
        for request in [
            format!("POST /{token}/ HTTP/1.1\r\nHost: {host}\r\n\r\n"),
            format!("GET /{token}/ HTTP/1.1\r\n\r\n"),
            format!("GET /{token}/ HTTP/1.1\r\nHost: console.example\r\n\r\n"),
            format!("GET /{token}/ HTTP/1.1\r\nHost: {host}\r\nHost: other\r\n\r\n"),
            "\0\u{1}\u{2}\r\n\r\n".to_owned(),
        ] {
            assert!(is_refusal(&served.ask(request.as_bytes())?), "{request}");
        }
        Ok(())
    }

    #[test]
    fn a_request_without_end_is_refused() -> io::Result<()> {
        let served = at_home()?;
        let mut request = format!("GET /{}/ HTTP/1.1\r\nX: ", served.token).into_bytes();
        request.resize(MAX_REQUEST, b'a');
        assert!(is_refusal(&served.ask(&request)?));
        let headers = "X: a\r\n".repeat(MAX_HEADERS + 1);
        let request = format!("GET /{}/ HTTP/1.1\r\n{headers}\r\n", served.token);
        assert!(is_refusal(&served.ask(request.as_bytes())?));
        Ok(())
    }

    #[test]
    fn slow_connections_end_and_leave_room_to_others() -> io::Result<()> {
        let served = at_home()?;
        let mut slow = (0..WORKERS)
            .map(|_| TcpStream::connect(served.address))
            .collect::<io::Result<Vec<_>>>()?;
        for link in &mut slow {
            link.write_all(b"GET / HT")?;
        }
        let begin = Instant::now();
        let page = served.get(&format!("/{}/", served.token))?;
        assert!(page.ends_with("the page"));
        assert!(begin.elapsed() >= Duration::from_millis(200));
        for link in &mut slow {
            assert_eq!(link.read(&mut [0; 16])?, 0);
        }
        Ok(())
    }

    #[test]
    fn a_device_of_another_network_gets_no_answer() -> io::Result<()> {
        let served = serve(Home::new(Ipv4Addr::new(192, 168, 1, 20), 24))?;
        let mut link = TcpStream::connect(served.address)?;
        assert_eq!(link.read(&mut [0; 16])?, 0);
        Ok(())
    }

    #[test]
    fn each_opening_has_its_own_word() -> io::Result<()> {
        let (one, other) = (at_home()?, at_home()?);
        assert_ne!(one.token, other.token);
        assert_eq!(one.token.len(), 22);
        Ok(())
    }
}
