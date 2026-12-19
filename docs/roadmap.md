# Roadmap

What works today is in [using.md](using.md); this page holds what is next and the open questions.

## Next

Decided ([planned.md](planned.md) has the detail):

- The [built-in assistant](planned.md#the-built-in-assistant): chat panel, asking in place,
  selectors, connections.
- [Voice dictation](planned.md#voice).
- Reviewing a pull request: [#20](https://github.com/JosephWest2/review_master/issues/20).
- [Precise navigation](planned.md#precise-navigation): a supplied SCIP index
  ([#260](https://github.com/JosephWest2/review_master/issues/260)), found indexes, an offer to
  build one, a live language server.
- [Go to implementation](planned.md#precise-navigation).
- The [symbols list](planned.md#reading-and-commenting).
- Comments and questions on [rendered Markdown](planned.md#reading-and-commenting).

Wanted, design not settled:

- Folding at the target, and folding unchanged functions.
- Hiding whitespace-only changes.
- Collapsing generated files, lock files and binaries by default.
- A changed-symbol outline per file.
- Moved-block detection.
- Suggested changes in comments: a comment carries a replacement for its lines, and the agent
  applies it.
- Rebindable keys.
- A searchable settings page.
- Rules for notifications.
- Starting the daemon from a service manager.
- Signed installers and automatic updates.
- Callbacks for orchestrators ([D6](decisions/platform.md#d6-feedback-delivery)).
- PSR-4 paths from `composer.json` for PHP.

## Open questions

The owner decides these.

| Question | See |
| --- | --- |
| Is changing code from inside Review Master wanted? | [D14](decisions/assistant.md#d14-changing-code-from-inside-review-master) |
| Should a plain click follow a name, as a setting to try? | [D15](decisions/reading.md#d15-pointing-not-a-cursor) |
| Without a pointer, is a reading mode needed for off-screen rows and screen-reader key conflicts? | [D15](decisions/reading.md#d15-pointing-not-a-cursor), [#39](https://github.com/JosephWest2/review_master/issues/39) |
| Claude Code's terms say a product must not restrict the client's sign-in; the lock-down removes provider keys. Can both hold? | [D10](decisions/assistant.md#d10-assistant-runtime) |
| Is remote review, or review of cloud agents' work, wanted? | |
| Which languages beyond the ten sampled should be measured against the bar? | [budgets.md](budgets.md#navigation-accuracy-bar-proposed) |
| Should history entries have a default age limit? | [D21](decisions/reviews.md#d21-a-queue-and-a-history-and-status-that-does-not-follow-git) |
| Are assistant conversations kept with the review, and for how long? | [planned.md](planned.md#the-built-in-assistant) |
| How much of a review goes in the assistant's prompt up front, and how much through tools? Settle by measurement. | [planned.md](planned.md#the-built-in-assistant) |
| Should answers be read aloud too? | [planned.md](planned.md#voice) |
| The assistant and the few settings that run code or send data: leave it, or have the built-in assistant show those changes for one click? The recommendation is the second; coding agents are unaffected. | [D12](decisions/principles.md#d12-settings) |
| Should a review write comments or approvals back to a pull request, or show its existing comments? | [#20](https://github.com/JosephWest2/review_master/issues/20) |
| Is one human reviewer permanent? | |
| Should an exploration ever be resolved? | [D25](decisions/reviews.md#d25-one-list-of-everything-and-plain-comment-and-question-boxes) |
| May an agent rewrite the note on an item the owner added? | [D33](decisions/reviews.md#d33-an-item-the-owner-added-is-the-owners) |
| May the reader add or change response options, may an option ask for more than a note, and may more than one be chosen? | [D18](decisions/reviews.md#d18-the-submission-sets-the-response-options) |
| Should a reply that asks you something return a review to the queue? | [D21](decisions/reviews.md#d21-a-queue-and-a-history-and-status-that-does-not-follow-git) |
| How long are annotation sets kept outside a review, and can you write annotations yourself? | [D20](decisions/assistant.md#d20-the-viewers-tools-are-open-to-any-agent) |
| Should guidance be composed from named parts that can be switched on and off, or stay text to edit? | [D19](decisions/principles.md#d19-mechanism-in-the-core-behaviour-in-configuration) |
| Should an explored repository appear in history, and can you start a review yourself? | [D22](decisions/reviews.md#d22-exploring-and-reviewing-are-one-system) |
| Keep the current defaults of the file filters and the pickers? | [D30](decisions/reading.md#d30-file-filters-in-the-explorer), [D29](decisions/reading.md#d29-a-compact-comparison-control-that-agents-can-set) |
| Should the summary box open on the first visit? | [D26](decisions/reading.md#d26-a-right-panel-that-can-be-put-away) |
| Keep `Shift-e` for filters, `i` for the summary and "vs" between the pickers? | |
| A process running as you can act as you. Is stating the limit enough? | [security.md](security.md#processes-running-as-you-no-boundary) |
| What are selectors to be called? | [D28](decisions/assistant.md#d28-model-effort-and-selectors-are-set-in-the-assistant-panel) |
