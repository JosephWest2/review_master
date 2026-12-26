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

| Status | Meaning |
| --- | --- |
| Works | The reader gets the intended answer: a jump, an outside answer, a card, or nothing where nothing is meant. |
| List | The reader gets a list, by design. Choosing from it needs type inference, which is left to the precise index. |
| Wrong, to fix | The reader gets a wrong answer today. It is to be fixed. |
| Gap, to fix | The reader gets a list or nothing where the code says which declaration is meant, or loses text or colour. It is to be fixed. |
| Limit | The reader gets less than the code says, and no fix is planned. |
| To be removed | The code for this case is to be removed, provided the reader then gets a list or nothing and never a wrong jump. |
| Not supported | The language, file type or construct is not read. |

## Languages

- [Every language](parser-support/every-language.md)
- [C](parser-support/c.md)
- [C++](parser-support/cpp.md)
- [C#](parser-support/csharp.md)
- [CSS](parser-support/css.md)
- [Go](parser-support/go.md)
- [Java](parser-support/java.md)
- [JavaScript and TypeScript](parser-support/javascript-typescript.md)
- [PHP](parser-support/php.md)
- [Python](parser-support/python.md)
- [Rust](parser-support/rust.md)
- [Highlight-only formats](parser-support/highlight-only.md)

`make parser-counts` prints how many entries have each status, per page and in total.
