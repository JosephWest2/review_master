import { expect, test, vi } from "vitest";
import { checkout } from "../src/checkout";
import { post, TimeoutError } from "../src/provider";

vi.mock("../src/provider", { spy: true });

const order = { id: "o-1042", email: "ada@example.com", card: "tok_1", total: 2400 };
const paid = { id: "p-1", paidAt: "2026-06-03T09:41:00Z" };

test("takes the payment", async () => {
  vi.mocked(post).mockResolvedValueOnce(paid);
  expect(await checkout(order)).toEqual(paid);
});

test("tries again when the provider does not answer", async () => {
  vi.mocked(post).mockRejectedValueOnce(new TimeoutError());
  vi.mocked(post).mockResolvedValueOnce(paid);
  expect(await checkout(order)).toEqual(paid);
});

test("sends the same key every time, so nobody pays twice", async () => {
  vi.mocked(post).mockClear();
  vi.mocked(post).mockRejectedValueOnce(new TimeoutError());
  vi.mocked(post).mockResolvedValueOnce(paid);
  await checkout(order);
  const [first, second] = vi.mocked(post).mock.calls.map(([, body]) => body);
  expect(first).toMatchObject({ key: order.id });
  expect(second).toEqual(first);
});
