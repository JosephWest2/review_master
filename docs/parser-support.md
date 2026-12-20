# Parser support

The built-in parser gives every reader navigation and highlighting with nothing installed. These
pages say, construct by construct, what a reader gets in each language, and what is to change. Each
row names its entry ids, and a row to fix or remove links its issue. A [navigation
fixture](../crates/server/tests/navigation/README.md) cites the id of the case it tests, and a
fixture's result settles a row's status.

On the pages, a **jump** goes straight to one declaration. A **list** shows the candidates, best
first, and the reader picks. An **outside answer** says the name comes from outside the repository.
A **card** is a reference card for a built-in name. **†** marks a row read from the code and not yet
run. Where a row has several entries, its statuses follow their order.

## Statuses

| Status | Meaning | Entries |
| --- | --- | ---: |
| Works | The reader gets the intended answer: a jump, an outside answer, a card, or nothing where nothing is meant. | 220 |
| List | The reader gets a list, by design. Choosing from it needs type inference, which is left to the precise index. | 42 |
| Wrong, to fix | The reader gets a wrong answer today. It is to be fixed. | 11 |
| Gap, to fix | The reader gets a list or nothing where the code says which declaration is meant, or loses text or colour. It is to be fixed. | 80 |
| Limit | The reader gets less than the code says, and no fix is planned. | 26 |
| To be removed | The code for this case is to be removed, provided the reader then gets a list or nothing and never a wrong jump. | 30 |
| Not supported | The language, file type or construct is not read. | 10 |
| **Total** | | **419** |

## Languages

Each entry is counted once: on its own language's page if it has a row there (`all.*` on Every
language), otherwise on the first page in this table with a row for it. `make lint`
recounts both tables.

| Page | Works | List | Wrong, to fix | Gap, to fix | Limit | To be removed | Not supported |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Every language](parser-support/every-language.md) | 28 | 6 | 1 | 6 | 8 | 8 | 3 |
| [C](parser-support/c.md) | 14 | 3 | 0 | 5 | 1 | 1 | 2 |
| [C++](parser-support/cpp.md) | 13 | 3 | 1 | 7 | 2 | 3 | 0 |
| [C#](parser-support/csharp.md) | 26 | 8 | 2 | 7 | 1 | 4 | 1 |
| [Go](parser-support/go.md) | 19 | 3 | 3 | 6 | 0 | 0 | 1 |
| [Java](parser-support/java.md) | 16 | 0 | 0 | 6 | 0 | 0 | 0 |
| [JavaScript and TypeScript](parser-support/javascript-typescript.md) | 31 | 10 | 1 | 14 | 5 | 2 | 0 |
| [PHP](parser-support/php.md) | 11 | 1 | 0 | 10 | 1 | 0 | 1 |
| [Python](parser-support/python.md) | 24 | 4 | 0 | 8 | 5 | 1 | 0 |
| [Rust](parser-support/rust.md) | 31 | 4 | 3 | 11 | 2 | 11 | 2 |
| [Highlight-only formats](parser-support/highlight-only.md) | 7 | 0 | 0 | 0 | 1 | 0 | 0 |
