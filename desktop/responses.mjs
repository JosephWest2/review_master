import assert from "node:assert/strict";
// A JSON body read while waiting for a response, or undefined when the client
// cancelled that request or its page has since gone. The reader replaces lookups
// all the time, so a response can lose its body after its headers arrive. The
// wait goes on, and still times out if the expected response never comes.
export async function liveBody(response) {
  try {
    return await response.json();
  } catch (error) {
    const failure = response.request().failure();
    const gone = failure
      ? failure.errorText === "net::ERR_ABORTED"
      : error.message.includes("a response that was navigated away from");
    if (gone) return;
    throw error;
  }
}

// The toolbar shows a comparison or a layout as soon as it is chosen. These find
// the button only once that is also what the code shows.
export const comparison = (page) =>
  page.locator('.selector[aria-label="Compare with"][aria-busy="false"]');
export const layout = (page, name) => showing(page, name).and(page.locator('[aria-busy="false"]'));
// The button of the menu names everything that is chosen in it.
export const showing = (page, name) => page.locator(`.viewButton[aria-label*="${name}"]`);
// Chooses in that menu with the keyboard, so that the mouse stays where it is.
export async function setLayout(page, name) {
  await page.locator(".viewButton").press("Enter");
  await page.locator(".menu:popover-open button").filter({ hasText: name }).press("Enter");
  await page.keyboard.press("Escape");
}
// The top bar says so when the newest changes of a review are not on screen, or not
// as the agent sent them. A click leads to them.
export const news = (page) =>
  page.locator(".standing button").filter({ hasText: "The agent has sent changes" });
export const whole = (page) =>
  page.locator(".standing button").filter({ hasText: "Back to the whole review" });
// The top bar is one row. Whatever its title, each thing in it can be seen and clicked.
export async function barFits(page, what) {
  const wrong = await page.locator(".top").evaluate((bar) => {
    const box = (el) => el.getBoundingClientRect();
    const { top, bottom, left, right } = box(bar);
    const all = ".badge, .hold > *, .response, .spacer, :is(button, h1):not(.hold *)";
    const shown = [...bar.querySelectorAll(all)].filter((el) => box(el).width > 0);
    const name = (el) => el.ariaLabel || el.textContent || el.className;
    const out = shown.filter((el) => {
      const at = box(el);
      const inside = at.top >= top - 1 && at.bottom <= bottom + 1;
      return !inside || at.left < left - 1 || at.right > right + 1;
    });
    // In their order, and none over another.
    const row = [...bar.children].filter((el) => box(el).width > 0);
    const over = row.filter((el, i) => i && box(el).left < box(row[i - 1]).right - 1);
    return [...out, ...over].map(name);
  });
  assert.deepEqual(wrong, [], `out of the top bar or its row: ${what}`);
}
// Summary has what changed since a revision, and the revisions themselves.
export async function since(page, revision) {
  await page.locator(".summaryToggle").click();
  await page.locator(".revisions summary").click();
  await page.locator(".revisions").getByLabel(`What changed since revision ${revision}`).click();
}
export async function openRevision(page, revision) {
  await page.locator(".summaryToggle").click();
  await page.locator(".revisions summary").click();
  await page.locator(".revisions").getByLabel(`Open revision ${revision}`).click();
}

// The key for the editor does nothing until the page knows that the file is on disk.
export const editorReady = (page) =>
  page.locator('button[aria-label="Open in editor"]:enabled').waitFor();

// Follows the requests to one part of the daemon. The function it returns waits
// until none is open. An answer can lead to the next request, so there has to be
// none twice. The stream of events never ends.
export function settles(page, path) {
  const open = new Set();
  page.on("request", (r) => r.url().includes(path) && !/events$/.test(r.url()) && open.add(r));
  for (const end of ["requestfinished", "requestfailed"]) page.on(end, (r) => open.delete(r));
  return async () => {
    for (let quiet = 0; quiet < 2; quiet = open.size ? 0 : quiet + 1)
      await page.evaluate(
        () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
      );
  };
}

// Right after a page's first route is set, Chrome can still send a request past
// it. Once one is caught, all later ones are.
export async function routesApply(page) {
  const probe = "**/route-probe";
  let caught = false;
  const catches = (route) => {
    caught = true;
    return route.abort();
  };
  await page.route(probe, catches);
  while (!caught) await page.evaluate(() => fetch("/route-probe").catch(() => {}));
  await page.unroute(probe, catches);
}
