# Questions for the owner

Each passage below is the only statement of something that reads like a requirement, and the
readers doubted it is still wanted. Cutting it is the owner's decision. Until it is answered, the
executing agent moves the passage unchanged to the page named. Line numbers are at `b7d8fa01`.

## Q1. The table of where each original request is addressed

[overview.md, lines 383–431](../overview.md#where-each-requirement-is-addressed): "This index
covers the full design, including planned features." A 43-row table maps each request you made
to the page that answers it. Every row's content is stated elsewhere. It is the only record of the
original requests as a list.

Options: keep it as `history/requirements.md`, or cut it and rely on Git history.

## Q2. What the code renderer must do

[roadmap.md, lines 98–116](../roadmap.md#spike-2-viewer), the method for spike 2: the custom
renderer "must have: the target under the pointer (found through wrapped lines, tabs, text that is
not ASCII, split view and removed lines…), a blurb that opens under any line, selection and copy
across off-screen rows, search in the file, wrapped lines, unified and split view".

It is tested on files of 500, 5,000 and 20,000 lines in Chromium, Firefox, WebKitGTK and Safari,
with a screen reader and the keyboard alone. Lines 94–96 say this "stays as the list of what the
renderer has to do". No other page lists it.

Options: keep it as a `Requirements` section in `reading/performance.md`, or keep it only in
`history/spikes.md` as a past plan.

## Q3. Language goals with no grammar behind them

[code-intelligence.md, lines 1051–1059](../code-intelligence.md#languages): "**Navigate:**
Kotlin, Swift, Ruby, Zig, Lua." and SQL in the highlight list. None of these has a grammar
today (`all.hl.no-grammar-languages` in #275).

Options: keep them as goals in `parser-support.md`, or drop them until one is planned.

## Q4. Renamed settings keep working

[configuration.md, lines 447–451](../configuration.md#stability): "When a setting is renamed,
the old key keeps working as an alias and `rvw config` says what it became." There is no alias
mechanism in the code. Only the report on removed settings exists.

Options: keep it as a requirement for the first rename, or cut it.

## Q5. The 2026-12-11 survey of agent clients

[decisions.md, lines 372–385](../decisions.md#d10-assistant-runtime), in D10: "An outside
review looked at the three clients installed on the owner's machine and at each vendor's
published pages." It gives client versions, the options each has, and their terms as the review
reported them. Nothing else records it.

Options: keep it in `decisions/d10-assistant-runtime.md` as the evidence for the decision, or
cut it as dated.

## Q6. Why the command is `rvw`

[mcp-api.md, line 1227](../mcp-api.md#calling-a-command-proposed): "`rvm` was considered and
rejected because it is Ruby Version Manager's command."

Options: keep one sentence in `agents/cli.md`, or cut it.

## Q7. Budgets no one has measured

[measurements.md, lines 741–745](../measurements.md#desktop-and-browser): "The 500 ms local
dictation target needs a speech provider. The assistant's provider latency needs a connected
model." This is the only statement that two budgets in `overview.md` were never measured.

Options: keep it in `measurements/README.md` as the list of budgets not yet measured, or cut
it.

## Q8. Voice settings that are not in the registry

[voice.md, lines 61–64](../voice.md#providers): "The provider, the model, the microphone, the
language (automatic by default), whether to translate to English, silence trimming, the clean-up
pass and its instructions, the key and its mode, and a list of words to always spell a certain
way." Voice is not built, and none of these settings is declared in the registry.

Options: keep the list in `assistant/voice.md` as the plan, or cut it until voice is built.

## Q9. Issue #47 as the only home of a measurement

[measurements.md, lines 137–175, 206–216, 455–462 and 518–538](../measurements.md#store-and-rendering-times-in-the-same-trials):
store and rendering timings, scrolling gaps and lookup diagnostics. Issue #47 holds the same
numbers, word for word. An issue is not a document: it can be edited or closed, and it is not in
the repository.

Options: keep these numbers on `measurements/` pages, or let issue #47 be their only home and
cut them. Until you answer, the eight rows move unchanged to `measurements/README.md`.

## Questions about the layout

- **One page per decision.** The plan gives each of the 35 decisions its own page, about 40
  lines each, with an index grouped by topic. The other choice is five topic pages, each near the
  size limit. One page per decision keeps the links stable.
- **Parser-support notes over the size limit.** Several of #275's implementation-notes pages
  are 450 to 740 lines. They are tables by entry id rather than prose. The choices are to split
  each by area (definitions, uses, documentation, highlighting) or to exempt notes pages from the
  limit.
- **Status labels that the code has overtaken.** The readers found "proposed" on behaviour that
  is built: D4, D5, D6, D7, D9, D21, D22 and D33 in the decision table, and parts of
  `review-model.md`, `ui.md` and `assistant.md`. The plan corrects a label only where a test or the
  code shows the behaviour, and lists each correction in the pull request. A decision's status
  stays as it is unless you accept it. Only you move a decision to accepted.
