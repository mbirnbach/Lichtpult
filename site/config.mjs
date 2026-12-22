// Everything that changes at launch is here.
export default {
  // Where the site lives. Used for canonical links, the sitemap and link previews.
  url: 'https://lichtwerk.lighting',

  // Set to true once downloads exist. Until then the site says that Lichtwerk is still being tested.
  released: false,
  version: '0.1.0',

  // Set to true once the repository is public. Until then nothing links to it.
  repoPublic: false,
  repo: 'https://github.com/mbirnbach/Lichtwerk',

  // File names in the GitHub release.
  files: {
    mac: ['Lichtwerk-macos.dmg'],
    windows: ['Lichtwerk-windows.zip'],
    linux: ['Lichtwerk-linux.tar.gz'],
  },

  // German sites usually need an imprint. Lines of name, address and e-mail; null leaves the page out.
  imprint: null,
};
