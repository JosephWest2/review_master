import { sendReceipt } from "./email";
import { type Order, saveOrder } from "./orders";
import { charge } from "./payments";
import { withRetry } from "./retry";

/** Takes the payment, keeps the order and sends the receipt. */
export async function checkout(order: Order) {
  const payment = await withRetry(() => charge(order));
  await saveOrder({ ...order, paidAt: payment.paidAt });
  await sendReceipt(order.email, payment);
  return payment;
}
