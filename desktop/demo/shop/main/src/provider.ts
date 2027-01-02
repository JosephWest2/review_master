/** The payment provider did not answer in time. The charge may still have gone through. */
export class TimeoutError extends Error {}

const url = "https://pay.example/v1";

/** Sends one request to the payment provider and waits up to 5 seconds. */
export async function post<T>(path: string, body: object): Promise<T> {
  const signal = AbortSignal.timeout(5000);
  try {
    const reply = await fetch(url + path, {
      method: "POST",
      body: JSON.stringify(body),
      signal,
    });
    if (!reply.ok) throw new Error(`Payment refused: ${reply.status}`);
    return await reply.json();
  } catch (error) {
    throw signal.aborted ? new TimeoutError("No answer") : error;
  }
}
