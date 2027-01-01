import { TimeoutError } from "./provider";

const pause = (ms: number) =>
  new Promise((done) => setTimeout(done, ms));

/** Runs a task up to three times if it gets no answer. */
export async function withRetry<T>(task: () => Promise<T>) {
  for (let attempt = 1; ; attempt++) {
    try {
      return await task();
    } catch (error) {
      if (!(error instanceof TimeoutError)) throw error;
      if (attempt === 3) throw error;
      await pause(attempt * 500);
    }
  }
}
