// Everything that changes at launch is here.
export default {
  // Where the site lives. Used for canonical links, the sitemap and link previews.
  url: 'https://lichtwerk.lighting',

  // Set to true once downloads exist. Until then the site says that Lichtwerk is still being tested.
  released: false,
  version: '0.2.0',

  // Set to true once the repository is public. Until then nothing links to it.
  repoPublic: false,
  repo: 'https://github.com/mbirnbach/Lichtwerk',

  // File names in the GitHub release. {v} is the version.
  files: {
    mac: { app: 'Lichtwerk-{v}-macos-universal.dmg' },
    windows: { app: 'Lichtwerk-{v}-windows-x64-setup.exe', portable: 'Lichtwerk-{v}-windows-x64-portable.zip' },
    linux: { deb: 'lichtwerk_{v}_amd64.deb', appimage: 'Lichtwerk-{v}-linux-x86_64.AppImage', flatpak: 'Lichtwerk-{v}-linux-x86_64.flatpak', usb: '70-lichtwerk.rules' },
  },

  // German sites usually need an imprint. Lines of name, address and e-mail; null leaves the page out.
  imprint: null,
};
