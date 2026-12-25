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
