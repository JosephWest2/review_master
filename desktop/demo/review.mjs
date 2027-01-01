// Reviewing an agent's change. The example is a small shop: its main branch, the agent's
// change ("retry") and what the agent sends after the comment ("fix").
import { fileURLToPath } from "node:url";
import { news } from "../responses.mjs";

const shop = (version) => fileURLToPath(new URL(`shop/${version}`, import.meta.url));

const change = {
  title: "Retry slow payments",
  why: "About 1 in 200 orders fails because the payment provider answers too late.",
  summary: "Checkout now tries a payment up to three times.",
  items: [
    {
      id: "retry",
      path: "src/retry.ts",
      lines: [[6, 17]],
      note: "Only a timeout is tried again, up to three times.",
    },
    {
      id: "checkout",
      path: "src/checkout.ts",
      lines: [[8, 8]],
      note: "The payment now goes through `withRetry`.",
    },
    {
      id: "test",
      path: "test/checkout.test.ts",
      lines: [[15, 19]],
      note: "One timeout, then a payment that works.",
    },
  ],
};
const comment = "Each retry gets a new key, so a late answer charges the card twice.";
const reply = "You're right. Every try now sends the order's id as its key. I added a test.";
const fix = {
  notes: "Every try of a payment now sends the same key.",
  items: [
    {
      id: "key",
      path: "src/payments.ts",
      lines: [[13, 19]],
      note: "The key is now the order's id.",
    },
    {
      id: "twice",
      path: "test/checkout.test.ts",
      lines: [[21, 29]],
      note: "The first answer is lost. The second request must be the same.",
    },
    ...change.items.slice(0, 2),
  ],
};

export default {
  repository: "shop",
  agent: "slow-payments",
  opens: "shop",
  prepare({ git, commit }) {
    commit(shop("main"), "Take payments at checkout");
    git("switch", "-qc", "retry-payments");
    commit(shop("retry"), "Retry slow payments");
    git("switch", "-q", "main");
    return "src/orders.ts";
  },
  steps(film, { repo, git, commit, agent }) {
    const { page } = film;
    const find = (selector) => page.locator(selector);
    const line = (text) => find("#source .source").filter({ hasText: text }).first();
    const note = (text) => find(".note").getByText(text);
    let review;
    return {
      "Open the review": async () => {
        await film.hold(1000);
        const body = { repo, base: "main", head: "retry-payments", mode: "blocking", ...change };
        review = agent("submit", body).review_id;
        const notice = find(".messages > div").filter({ hasText: change.title });
        await film.until(notice);
        await film.hold(900);
        film.say("Open the review");
        await film.click(notice.getByRole("button", { name: "Open", exact: true }), 900);
        await film.until(find(".summary"));
        await film.hold(2800);
      },
      "Reading list": async () => {
        film.say("Reading list");
        await film.click(find('.item[data-item="retry"] .itemLink'), 900);
        await film.until(note("Only a timeout"));
        await film.hold(3200);
      },
      "Check off and next": async () => {
        film.say("Check off and next", "x");
        await film.press("x");
        await film.until(note("The payment now goes"));
        await film.hold(2400);
      },
      "Go to definition": async () => {
        film.say("Go to definition", "g");
        await film.move(film.name("withRetry(() => charge(order));", "charge"), 900);
        await film.until(find(".signature"));
        await film.hold(1600);
        await film.press("g");
        await film.until(line("export async function charge"));
        await film.hold(1600);
      },
      "Comment on line": async () => {
        await film.move(film.name("key: randomUUID(),", "randomUUID"), 800, { x: 1.3, y: 0.6 });
        await film.hold(900);
        film.say("Comment on line", "c");
        await film.press("c");
        await film.until(find(".blurb textarea"));
        await film.type(comment);
        await film.hold(700);
        film.say("Post comment", "Ctrl-Enter");
        await film.press("Control+Enter");
        await film.hold(1000);
      },
      "Answer by the agent": async () => {
        film.say("Answer by the agent");
        const { threads } = agent("list", { repo, open_threads: true });
        agent("reply", { thread_id: threads[0].id, body: reply, state: "addressed" });
        const mark = find("#source .marker.answered");
        await film.until(mark);
        await film.click(mark, 700);
        await film.until(find(".reply").filter({ hasText: "right" }));
        await film.hold(3400);
        await film.press("Escape");
      },
      "Open the revision": async () => {
        git("switch", "-q", "retry-payments");
        commit(shop("fix"), "Use one payment key per order");
        agent("revise", { review_id: review, head: "retry-payments", ...fix });
        await film.until(news(page));
        await film.hold(700);
        film.say("Open the revision");
        await film.click(news(page), 900);
        await film.until(find(".summary"));
        await film.hold(1500);
      },
      "Changes since the last revision": async () => {
        film.say("Changes since the last revision");
        const since = find(".summary").getByText("What changed since revision 1", { exact: true });
        await film.click(since, 800);
        await film.until(line("key: order.id,"));
        await film.hold(2700);
      },
      "Next entry": async () => {
        film.say("Next entry", "j");
        await film.press("j");
        await film.until(note("The first answer is lost."));
        await film.hold(2800);
        film.say("Check off and next", "x");
        await film.press("x");
        await film.until(note("The payment now goes"));
        await film.hold(1000);
      },
      Respond: async () => {
        film.say("Respond", "r");
        await film.press("r");
        const dialog = find("dialog[open]");
        await film.until(dialog);
        await film.hold(900);
        await film.click(dialog.locator(".option").filter({ hasText: "Approve" }), 800);
        await film.hold(600);
        await film.click(dialog.getByRole("button", { name: /Record response/ }), 800);
        await film.hold(1500);
      },
    };
  },
};
