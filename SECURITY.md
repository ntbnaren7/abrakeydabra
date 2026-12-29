# Security

Abrakeydabra can type and click on your computer, so security reports matter here.

## Reporting a problem

Please do not open a public issue. Use
[a private report](https://github.com/ntbnaren7/abrakeydabra/security/advisories/new)
(the repository's *Security* tab, then *Report a vulnerability*). Say which version and
system you used, and how to reproduce it.

This is a spare-time project, so there is no guaranteed response time and no bounty.
Only the latest version gets fixes.

## What it should protect against

Anything that breaks one of these is a security problem:

- Nobody on the network can read what you type, change it, or send keys of their own.
- A computer can only connect after both people have confirmed the same number.
- On a Mac, another program cannot add a trusted computer or read the secret key.
- On Windows, other users of the PC cannot read them either.
- An update on a Mac only installs an app with the certificate of this project, and only a
  newer version.

## Known limits

- On Windows, a program running as you can get at the pairing. It could already read
  and send keys without this app.
- Programs with administrator rights can get around all of this, on both systems.
- Someone on your network can see that the app is running and the computer's name while
  it is looking for the other one, and can disturb the connection.
- The downloads are not signed with certificates that Apple or Microsoft approve, so your
  computer cannot check who made them. Only download from this repository, or build it
  yourself.

How the protection works: [docs/how-it-works.md](docs/how-it-works.md#5-keeping-it-private-coresecurers)
