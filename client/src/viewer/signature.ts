import { documentation } from "./documentation";
import { element } from "./paint";

interface Signature {
  form: string;
  tag?: string;
  origin: string;
  help?: string;
  path?: string;
  language?: string;
  container?: string;
}

// A signature is a bounded line, often just the beginning of a declaration.
// Color recognizable tokens without parsing a partial file or sending syntax
// runs with every link. Unrecognized text always stays in its original slice.
const languages = new Map<string, Set<string>>();
function register(aliases: string, words: string) {
  const keywords = new Set(words.split(" "));
  for (const alias of aliases.split(" ")) languages.set(alias, keywords);
  return keywords;
}
const rust = register(
  "rs rust",
  "pub crate fn impl unsafe extern async const static let mut struct trait type enum mod where for in as dyn ref move use union",
);
const js = register(
  "js jsx mjs cjs javascript node nodejs ts tsx mts cts typescript",
  "export default declare async abstract function class new interface extends implements static const let var type enum namespace readonly public private protected",
);
const python = register(
  "py pyw pyi python statistics",
  "def async class lambda or and not in is from import",
);
register("go golang", "func type struct interface map chan var const package");
register(
  "java cs csx csharp c# c h cpp cc hh cxx hxx hpp ipp tcc inl cppm c++ php php8 phtml",
  "public private protected static final abstract class struct enum interface new extends implements throws virtual override async sealed internal partial const readonly ref out in volatile extern inline typedef template typename namespace union auto function record synchronized",
);
const types = new Set(
  "bool boolean byte char double float float32 float64 long short signed unsigned void object string str list dict number any unknown never error rune complex64 complex128 uintptr comparable".split(
    " ",
  ),
);

function syntax(text: string, language: string, code: HTMLElement) {
  const keywords = languages.get(language);
  if (!keywords) {
    code.textContent = text;
    return;
  }
  const tokens =
    /\/\/.*|\/\*.*?(?:\*\/|$)|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|[\p{ID_Start}_$][\p{ID_Continue}$]*|\d[\w.]*|->|=>|[=#"'`]/gu;
  let offset = 0;
  for (let match = tokens.exec(text); match; match = tokens.exec(text)) {
    const word = match[0];
    const index = match.index;
    const next = text.slice(index + word.length).trimStart();
    let style: string;
    if (word === "#" && keywords === python) {
      code.append(
        text.slice(offset, index),
        element("span", "t-comment", text.slice(index)),
      );
      return;
    }
    if (word.startsWith("/")) {
      if (keywords === python) break;
      style = "comment";
    } else if (/^["'`]/.test(word)) {
      // A pair of Rust lifetimes can look like one quoted string.
      if (
        keywords === rust &&
        word.startsWith("'") &&
        word[1] !== "\\" &&
        [...word].length !== 3
      ) {
        tokens.lastIndex = index + 1;
        continue;
      }
      if (word.length === 1) break;
      style = "string";
    } else if (/^\d/.test(word)) style = "number";
    else if (
      /^(true|false|True|False|None|null|nil|undefined|iota)$/.test(word)
    )
      style = "constant";
    else if (
      (keywords.has(word) &&
        !(keywords === js && next.startsWith("(") && word === "type")) ||
      /^(return|throw|yield|await)$/.test(word)
    )
      style = "keyword";
    else if (/^(=|=>|->)$/.test(word)) style = "operator";
    else if (
      next.startsWith("(") ||
      /^<[^;{}]*>\s*\(/.test(next) ||
      (keywords === js && /^=\s*(async\s+)?(function\b|.*=>)/.test(next))
    )
      style = "function";
    else if (
      /^[A-Z]/.test(word) ||
      types.has(word) ||
      /^(?:[iu](?:8|16|32|64|128|size)|f32|f64|u?int(?:8|16|32|64)?)$/.test(
        word,
      )
    )
      style = "type";
    else continue;
    code.append(text.slice(offset, index), element("span", `t-${style}`, word));
    offset = index + word.length;
  }
  code.append(text.slice(offset));
}

export function signatureCode(form: string, language?: string) {
  const code = element("code", "declaration");
  syntax(form, language?.toLowerCase() ?? "", code);
  return code;
}

export function signatureCard({
  form,
  tag,
  origin,
  help,
  path,
  language,
  container,
}: Signature) {
  const syntax = language ?? path?.split(".").pop();
  const card = element("div", "symbolCard");
  const source = element("span", "definitionPath");
  if (container) source.append(element("strong", "cut", container));
  source.append(element("span", "cut", origin));
  card.append(
    signatureCode(form, syntax),
    element("span", "provenance", tag),
    source,
  );
  if (help) card.append(documentation(help, syntax));
  return card;
}
