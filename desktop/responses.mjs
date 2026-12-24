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
