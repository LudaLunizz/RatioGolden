# Security policy

## Reporting a vulnerability

Please report it **privately**, not in a public issue.

Go to the **Security** tab of this repository, choose **Report a vulnerability**, and fill in the form. Only you and the maintainer can see the report.

Can't use the form (for example in a private repository)? Write to hello@ludalunizz.com instead, with "Security" in the subject.

Please include:

- what happens and why you think it is a security problem,
- the steps to reproduce it,
- the RatioGolden version (the commit or release) and your system.

You will get an acknowledgement as soon as I see the report. For a verified problem I aim to have a fix released within about 90 days, and I will tell you if it will take longer. If you want to be credited in the release notes, say so.

## Supported versions

Only the latest release (or the latest `main`, while there is no release) gets security fixes.

## What is in scope

- Reading the input file through `ffprobe`/`ffmpeg` (started as child processes with an argument list, no shell).
- Writing the CSV and the overlay file: a path that would overwrite the input must be refused.
- The skill: the shell commands it tells Claude Code to run (`pdftoppm`, `soffice`, `ratio-golden`) on file names the user gives.

RatioGolden opens no network connection itself and uses no credentials and no crate dependencies. An input that is not a local file (a URL) is handed to ffmpeg, which may connect to it.

## What is not a vulnerability by itself

- Bugs in ffmpeg, poppler or LibreOffice when they open a malicious file: report those upstream.
- Overwriting an existing output file you named with `--csv` or `--show` (that is what the option asks for).
- Large inputs using a lot of CPU, RAM or time.

## Disclosure

Please give me the time above before you publish details. When a fix is released I will publish a GitHub security advisory that names the affected versions.
