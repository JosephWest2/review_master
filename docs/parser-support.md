# Parser support

The built-in parser gives every reader navigation and highlighting with nothing installed. These
pages say, construct by construct, what a reader gets in each language, and what is to change. Each
row names its entry ids. A [navigation fixture](../crates/server/tests/navigation/README.md) cites
the id of the case it tests, and a fixture's result settles a row's status.

On the pages, a **jump** goes straight to one declaration. A **list** shows the candidates, best
first, and the reader picks. An **outside answer** says the name comes from outside the repository.
A **card** is a reference card for a built-in name. **†** marks a row read from the code and not yet
run. Where a row has several entries, its statuses follow their order.

## Statuses

| Status | Meaning | Entries |
| --- | --- | ---: |
| Works | The reader gets the intended answer: a jump, an outside answer, a card, or nothing where nothing is meant. | 171 |
| List | The reader gets a list, by design. Choosing from it needs type inference, which is left to the precise index. | 42 |
| Wrong, to fix | The reader gets a wrong answer today. It is to be fixed. | 30 |
| Gap, to fix | The reader gets a list or nothing where the code says which declaration is meant, or loses text or colour. It is to be fixed. | 63 |
| Limit | The reader gets less than the code says, and no fix is planned. | 28 |
| To be removed | The code for this case is to be removed, provided the reader then gets a list or nothing and never a wrong jump. | 30 |
| Not supported | The language, file type or construct is not read. | 10 |
| **Total** | | **374** |

## Languages

| Page | Works | List | Wrong, to fix | Gap, to fix | Limit | To be removed | Not supported |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Every language](parser-support/every-language.md) | 24 | 6 | 3 | 7 | 8 | 8 | 3 |
| [C](parser-support/c.md) | 11 | 3 | 1 | 5 | 2 | 1 | 2 |
| [C++](parser-support/cpp.md) | 10 | 4 | 2 | 2 | 3 | 3 | 0 |
| [C#](parser-support/csharp.md) | 22 | 9 | 2 | 4 | 1 | 4 | 1 |
| [Go](parser-support/go.md) | 7 | 2 | 3 | 5 | 0 | 0 | 1 |
| [Java](parser-support/java.md) | 13 | 0 | 2 | 5 | 0 | 0 | 0 |
| [JavaScript and TypeScript](parser-support/javascript-typescript.md) | 29 | 9 | 4 | 13 | 5 | 2 | 0 |
| [PHP](parser-support/php.md) | 5 | 2 | 5 | 8 | 1 | 0 | 1 |
| [Python](parser-support/python.md) | 20 | 4 | 3 | 6 | 5 | 1 | 0 |
| [Rust](parser-support/rust.md) | 23 | 3 | 5 | 8 | 2 | 11 | 2 |
| [Highlight-only formats](parser-support/highlight-only.md) | 7 | 0 | 0 | 0 | 1 | 0 | 0 |
