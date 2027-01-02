# 0107: Releases are signed in protected jobs of CI

Status: accepted (2026-12-30), amends [0060](0060-releases-signed-outside-ci.md) (where a release is signed)

## Context
Record 0060 kept the release keys out of CI: whoever held them downloaded about 5 GB, signed them on a Linux machine and sent them back. It named the other way, a protected job, for the day signing by hand would prove too heavy. The project owner chose that way before the first release, knowing what it risks.

There are two keys. A console accepts only updates signed by the update key, and the firmware of a machine that trusts the boot key starts what it signed. **A stolen update key cannot be replaced on a console**, which takes a new one only from an update signed by the old one.

## Decision
**Two jobs sign, and each gets one key.** In the workflow `release`, once every scenario has passed:

1. `sign-boot-files` puts the signature of the boot key on what the firmware checks, inside the files, and lists the hashes of the result.
2. `sign-list` signs that list, one small file, with the update key.

Both name the [environment](https://docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments) `release` of GitHub, whose secrets are the two private keys, the certificate and the passphrase. GitHub gives them to no other job, and to these under the rules of the environment:

- The project owner approves each job, from a browser or GitHub's application: twice for a release.
- Only `main` may use the environment: not a pull request, the merge queue, another branch or a tag.
- Administrators cannot pass over these rules.

The workflow reads these settings before it builds a release, and stops if they are not so, or if somebody else than the reviewer started it. A secret of the repository or of the organization would reach every workflow, so none holds a key.

**The jobs run as little as they can,** since anything that runs in one could take its key:

| Job | What runs beside the key |
|---|---|
| both | GitHub's runner, and its actions for the checkout and the artifacts, named by their commits |
| `sign-list` | GnuPG, on one file of a few lines |
| `sign-boot-files` | the container of Arch Linux that the other jobs use, named by its hash; packages of the pinned snapshot, whose signatures pacman checks, the Rust compiler among them; `bathynomos-release`, a crate of its own compiled in the job, with the 30 crates that `Cargo.lock` names by their hashes (`cargo xtask`, which signed until now, brings more than 220) |

They restore no cache, which every job of `main` can write and which can replace any file of the machine. They take from other jobs files to sign, those of the families of machines ([0069](0069-a-family-with-a-kernel-of-its-own.md)) among them since 2027-01-01, and no program; the public key they check these against is that of the repository. Their token only reads the repository. The keys are written to memory alone, and the runner is destroyed afterwards.

**A last job writes the draft,** without the keys, and the project owner publishes it. But anyone with a GitHub account can download the artifacts of a public repository, so **an approval cannot be taken back**: after the first, the installation medium starts on a machine that trusts the boot key; after the second, every console accepts the update it is given.

**The rehearsal runs the same two actions,** `sign-boot-files` and `sign-list`, on the same machines, with keys and a passphrase made for the run. Only the environment and its secrets are not rehearsed.

What 0060 decides on the build, the names of the files and their signatures does not change.

## What risk is left
- **Whoever can change `main` can take the keys** with a change of these jobs, once the project owner approves a run that holds it. A pull request merges without the review of a second person, so nothing but the review of the project's own agents stands before that approval. The split does not help here: a changed job can ask the environment for both keys. Signed outside CI, the same change could have one bad system signed, not take the key.
- **Whoever acts as the project owner on GitHub can approve,** or change the rules: with a stolen session, or a token or an application that has the right. Two-factor authentication protects the first. Agents that work on the project never approve these jobs ([AGENTS.md](../../AGENTS.md)), which is a rule for them and no barrier.
- **GitHub** is trusted with both keys. Arch Linux and the authors of the crates are with the boot key. So are the tools that open the files to sign (zstd, xz, mtools, erofs-utils, cryptsetup, systemd): a build taken over by one of its many parts could attack them with a file made for it.
- **After a theft of the update key,** the consoles already installed accept the thief's updates, if these reach them: from the release page of the project, or a USB drive. Publishing another key repairs only new installations.

The passphrase beside the keys protects nothing on GitHub. It is there so that the project owner uploads the keys as they are, without a copy in clear.

## Alternatives rejected
- **Signing outside CI,** as 0060 decided: the keys are safer there. It asks for a Linux machine and a transfer of 5 GB each way at each release, which the project owner does not want.
- **A key kept by a signing service** that never shows it: the workflow could only ask for signatures, and the access could be withdrawn. It costs money and an account. It remains the best repair of the first risk above.
- **An environment for each key:** a job changed on `main` would get one key at the first approval instead of both. But whoever gives the first gives the second to the same run minutes later, and the settings to make and to keep right would double.
- **One job with both keys,** for one approval instead of two: the update key, which nothing can replace, would be beside every tool that opens the files.
- **A program compiled in another job:** every job of a run can write artifacts, and the crates compiled there would be in the program all the same.

## Consequences
- GitHub refuses by itself a job that waits more than 30 days for its approval, and stops a run after 35. The files to sign are kept 31 days. Until a job is approved or rejected, no other run of `release` starts on `main`.
- A wrong secret stops a job before it hands anything over. Once it is corrected, "Re-run failed jobs" signs the same files, after another approval.
- The project owner keeps a copy of the keys offline: GitHub never shows a secret again.
- The check of the environment's settings, and the jobs in it, run for the first time with the first release (unverified).

## What would change it
A signing service within the project's means, a second maintainer who can approve what the first starts, or a sign that a key has leaked.
