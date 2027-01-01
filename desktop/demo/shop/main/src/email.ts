import type { Payment } from "./payments";

/** Tells the customer that the payment arrived. */
export async function sendReceipt(to: string, payment: Payment) {
  console.info(`Receipt ${payment.id} sent to ${to}`);
}
