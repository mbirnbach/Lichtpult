# Security

Please report security problems privately, not in a public issue:
[report a problem](https://github.com/mbirnbach/Lichtpult/security/advisories/new). English or German is fine.

Helpful are the version, the system, and the steps to see the problem. This is a project made in free
time, so an answer can take some days.

Only the [latest release](https://github.com/mbirnbach/Lichtpult/releases/latest) gets fixes.

Of special interest:

- files that do harm when opened: shows, Lightkey projects, GDTF, MVR and light types
- control from the network that does more than it should: OSC, OS2L, MCP, DMX input
- the AI assistant changing something without the permission it was given
- access keys for AI services or Hue Bridges that become readable for others

Art-Net, sACN and OSC have no passwords by design. Anyone in the same network can send them, so a
lighting network should be separate from the guest Wi-Fi.
