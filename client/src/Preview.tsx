import { For, type JSX, onCleanup, Show } from "solid-js";
import { FileIcon } from "./FileIcon";
import { fileIconsShown } from "./fileIcons";

// One small reader showing every colour that has a setting, and the text and
// parts of the code view, so that a change is seen beside everything it
// touches. It uses the reader's own classes, and paints directly what only a
// pointer, a keyboard or Find would bring out.
export function Preview() {
  // Called, because a literal style lands in the template, where the page's
  // content policy refuses it.
  const paint = (background: string, color = "ink") => ({
    background: `var(--${background})`,
    color: `var(--${color})`,
  });
  const ink = (color: string) => ({ color: `var(--${color})` });
  const line = (
    number: number,
    text: JSX.Element,
    kind = "",
    style?: JSX.CSSProperties,
  ) => (
    <code class={`cell ${kind}`}>
      <span class="number">{number}</span>
      <span class="sign">{{ head: "+", base: "−" }[kind]}</span>
      <span style={style}>{text}</span>
    </code>
  );
  const token = (kind: string, text: string) => (
    <span class={`t-${kind}`}>{text}</span>
  );
  // Its height goes by the sizes of text and window. preview.css needs it to
  // keep a focused setting clear of it.
  const size = new ResizeObserver(([{ target }]) => {
    const { offsetHeight } = target as HTMLElement;
    target
      .closest<HTMLElement>(".settings")
      ?.style.setProperty("--sample", `${offsetHeight}px`);
  });
  onCleanup(() => size.disconnect());
  return (
    <div
      ref={(el) => size.observe(el)}
      class="appearancePreview"
      role="img"
      aria-label="Preview"
    >
      <div class="flex" style={paint("bar")}>
        <span class="link">Accent</span>
        <strong style={ink("strong")}>Strong</strong>
        <span>Text</span>
        <span class="previewSubtle">Secondary</span>
        <small>Muted</small>
        <span class="btn primary">Send</span>
        <span class="btn">Button</span>
      </div>
      <div class="previewBody">
        <div class="previewPanel">
          <div class="current">Selected</div>
          <div style={paint("hover", "strong")}>Hover</div>
          <div class="previewFocus">Focus</div>
          <div style={ink("green")}>✓ Success</div>
          <div style={ink("red")}>Error</div>
          <span class="badge">Warning</span>
          <div style={ink("note")}>● Comment</div>
          <div style={ink("annotation")}>● Agent note</div>
          <Show when={fileIconsShown()}>
            <div class="previewIcons">
              <FileIcon name="src" folder />
              <For
                each={["main.rs", "app.ts", "setup.py", "README.md", "a.png"]}
              >
                {(name) => <FileIcon name={name} />}
              </For>
            </div>
          </Show>
        </div>
        <pre>
          {line(1, token("comment", "// Check the status"))}
          {line(
            2,
            <>
              {token("keyword", "const")} {token("function", "ready")}
              {token("punctuation", "(")}
              {token("variable", "status")}
              {token("punctuation", ")")} {token("operator", "=>")}{" "}
              {token("variable", "status")}.{token("property", "code")}{" "}
              {token("operator", "===")} {token("number", "200")}
            </>,
            "range",
          )}
          {line(
            3,
            <>
              {token("keyword", "return")}{" "}
              <span class="word t-string">{"'busy'"}</span>
              {";"}
            </>,
            "base",
          )}
          {line(
            3,
            <>
              {token("keyword", "return")}{" "}
              <span class="word t-string">{"'ready'"}</span>
              {";"}
            </>,
            "head",
          )}
          {line(
            4,
            <>
              {token("keyword", "new")} {token("constructor", "Store")}
              {"<"}
              {token("type", "Entry")}
              {">("}
              {token("constant", "true")}, {token("string", '"a')}
              {token("escape", "\\n")}
              {token("string", '"')})
            </>,
            "previewCurrent",
          )}
          {line(
            5,
            <>
              {"<"}
              {token("tag", "a")} {token("attribute", "href")}
              {"> "}
              {token("text", "# Heading")}
            </>,
          )}
          {line(
            6,
            <For
              each={[
                ["selection", "selection-ink", "selected"],
                ["match", "match-ink", "match"],
                ["match-current", "match-current-ink", "current"],
                ["use", "strong", "use"],
              ]}
            >
              {([fill, ink, text]) => (
                <>
                  <span style={paint(fill, ink)}>{text}</span>{" "}
                </>
              )}
            </For>,
          )}
          {line(7, <span class="previewLink">followed</span>)}
        </pre>
        <div class="previewStrip">
          <i style={paint("thumb")} />
          <i style={paint("added")} />
          <i style={paint("range")} />
          <i style={paint("match-current")} />
        </div>
      </div>
      <small style={paint("status", "muted")}>Status bar</small>
    </div>
  );
}
