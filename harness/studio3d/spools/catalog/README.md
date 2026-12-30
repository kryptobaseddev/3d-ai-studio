# Filament catalog

`sunlu.json`, `elegoo.json` and `bambu-lab.json`: every line the brand sells for 1.75 mm printers, with its named
colours, hex values, finish, usual empty spool weight, and the barcodes and product numbers known for each colour
(code, then grams on that spool). One colour to a row.

- **Don't edit those three.** `scripts/build_filament_catalog.py` rebuilds them.
- **Corrections go in `fixes.json`**: the same shape, in a list. It is laid over the built files by brand, line and
  colour name, and adds what is missing. `"drop": true` takes a colour out. `stems` are the first four digits of the
  numbers SUNLU puts on spools (02860311Z); a match on them is only ever a suggestion.
- A person's own additions can go in `filament-catalog.json` in the app's config folder, same shape again. Codes they
  teach the app by scanning live in their `spools.db`.
- Temperatures and drying are not here. They come from `easy/brands.py`.
- Two-colour spools for which the source gives only one average colour get plain colours from the words in their name.

Data: [Open Filament Database](https://openfilamentdatabase.org) (© 2025 SimplyPrint ApS and contributors) and
[SpoolmanDB](https://github.com/Donkie/SpoolmanDB) (© 2024 Donkie), both under the MIT licence:

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
> documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
> rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
> persons to whom the Software is furnished to do so, subject to the following conditions: The above copyright notice
> and this permission notice shall be included in all copies or substantial portions of the Software. THE SOFTWARE IS
> PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
> MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
> HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
> ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
