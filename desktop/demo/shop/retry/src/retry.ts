import { TimeoutError } from "./provider";

const pause = (ms: number) =>
  new Promise((done) => setTimeout(done, ms));

/** Runs a task up to three times. Only a timeout is worth another try. */
export async function withRetry<T>(task: () => Promise<T>) {
  for (let attempt = 1; ; attempt++) {
    try {
      return await task();
    } catch (error) {
      if (!(error instanceof TimeoutError) || attempt === 3) throw error;
      await pause(attempt * 500);
    }
  }
}
