# Contributing to Lichtpult

Thank you for helping! You do not have to write code: trying Lichtpult with real lights helps most right
now. Issues are welcome in English or German. *Du kannst gern auf Deutsch schreiben.*

## Without code

- **Try it with your lights and interface**, and [tell us how it went](https://github.com/mbirnbach/Lichtpult/issues/new?template=hardware.yml),
  also if everything worked. Lichtpult has only been tested with simulated devices so far.
- **Report a problem** with the [form](https://github.com/mbirnbach/Lichtpult/issues/new?template=bug.yml).
- **Suggest something**, best by describing what you want to do at your venue.
- **Improve the texts**: the [manual](docs/manual), the [website](site/README.md) or the [German words of the app](crates/app/lang/README.md).

Files you attach to an issue are public. Before you attach a show, check that it holds nothing private.

## With code

For anything bigger than a small fix, please open an issue first, so that nobody does work that does not
fit in the end. Issues marked [good first issue](https://github.com/mbirnbach/Lichtpult/labels/good%20first%20issue) are a good start.

1. Fork the repository and [build it](README.md#build-it-yourself).
2. Read the first part of [how it is built](docs/architecture.md). It has a table of what is where.
3. Make your change on a branch, with a test if it changes what the program does.
4. Run `cargo test --workspace`. If tests with timing fail on a busy computer, add `-- --test-threads=2`.
5. Open a pull request. The tests then run on Linux, Windows and macOS.

Good to know:

- **Keep to the style around your change.** The code is not formatted with `cargo fmt`, so please turn off
  formatting on save. Otherwise your change is hard to find among moved lines.
- **Every word in the app exists in English and German**, and a test checks that. If you do not speak
  German, say so in the pull request and we add it.
- **You do not need to make new screenshots** for the manual. We do that.
- **Your own settings stay safe while testing** if you set `LICHTPULT_LIGHTS=/tmp/lichtpult/lights` before
  starting the app. It then keeps light types there and its settings in the folder above.
- **Small pull requests** with one purpose are looked at sooner.
- **AI tools are fine.** You are responsible for the result: understand it, test it, and say so if you
  could not test something.

## What we cannot accept

Lichtpult reads Lightkey projects, and its behaviour was learned from the public user guide, from project
files and from what the program does on the outside. It has to stay that way:

- nothing from decompiling, disassembling or modifying Lightkey or any other closed program
- no pictures, gobos or light descriptions from Lightkey or other products whose license does not allow it
- no Lightkey project files in the repository, since they contain such light descriptions

## License

Lichtpult is under the [GNU General Public License](LICENSE), version 3 or later. By contributing, you
agree that your contribution is under the same license, and confirm that you may give it.

Please also read the [code of conduct](CODE_OF_CONDUCT.md). Report security problems [privately](SECURITY.md).
