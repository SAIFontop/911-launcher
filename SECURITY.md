# Security

Please report security problems privately: open a ticket on the
[911 Family Discord](https://discord.gg/c91) and ask for a launcher developer, or use
GitHub's **Report a vulnerability** button on this repository. Do not open a public issue.

Worth reporting in particular:

- the elevated helper (`crates/l911-helper`) and its named pipe,
- the update channel and its signature check,
- anything that writes outside the FiveM / CitizenFX folders or the launcher's own data.
