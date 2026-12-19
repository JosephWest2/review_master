# Parser support

The built-in parser gives every reader navigation and highlighting with nothing installed. These
pages say, construct by construct, what a reader gets in each language, and what is to change. Each
row names its entry ids. A [navigation fixture](../crates/server/tests/navigation/README.md) cites
the id of the case it tests, and a fixture's result settles a row's status.

## Statuses

| Status | Meaning | Entries |
| --- | --- | ---: |
| Works | The reader gets the intended answer: a jump, an outside answer, a card, or nothing where nothing is meant. | 175 |
| List | The reader gets a list, by design. Choosing from it needs type inference, which is left to the precise index. | 40 |
| Wrong, to fix | The reader gets a wrong answer today. It is to be fixed. | 21 |
| Gap, to fix | The reader gets a list or nothing where the code says which declaration is meant, or loses text or colour. It is to be fixed. | 68 |
| Limit | The reader gets less than the code says, and no fix is planned. | 25 |
| To be removed | The code for this case is to be removed. The reader then gets a list or nothing, never a wrong jump. | 29 |
| Not supported | The language, file type or construct is not read. | 10 |
| **Total** | | **368** |

## Languages

| Page | Works | List | Wrong, to fix | Gap, to fix | Limit | To be removed | Not supported |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Every language](parser-support/every-language.md) | 29 | 7 | 2 | 7 | 7 | 5 | 3 |
| [C](parser-support/c.md) | 11 | 3 | 1 | 5 | 2 | 1 | 2 |
| [C++](parser-support/cpp.md) | 10 | 2 | 1 | 2 | 5 | 3 | 0 |
| [C#](parser-support/csharp.md) | 21 | 9 | 1 | 5 | 0 | 5 | 1 |
| [Go](parser-support/go.md) | 7 | 2 | 2 | 5 | 0 | 0 | 1 |
| [Java](parser-support/java.md) | 13 | 0 | 2 | 5 | 0 | 0 | 0 |
| [JavaScript and TypeScript](parser-support/javascript-typescript.md) | 30 | 9 | 3 | 14 | 3 | 2 | 0 |
| [PHP](parser-support/php.md) | 4 | 2 | 4 | 9 | 1 | 0 | 1 |
| [Python](parser-support/python.md) | 20 | 4 | 1 | 7 | 5 | 1 | 0 |
| [Rust](parser-support/rust.md) | 23 | 2 | 4 | 9 | 1 | 12 | 2 |
| [Highlight-only formats](parser-support/highlight-only.md) | 7 | 0 | 0 | 0 | 1 | 0 | 0 |

[Open pull requests](parser-support/open-pull-requests.md) names four pull requests that would
add rows, and the question they raise.
