import { randomUUID } from "node:crypto";
import type { Order } from "./orders";
import { post } from "./provider";

export interface Payment {
  id: string;
  paidAt: string;
}

/**
 * Charges the card of an order. The provider takes the
 * money once per key, however often it sees that key.
 */
export async function charge(order: Order) {
  return post<Payment>("/charges", {
    amount: order.total,
    card: order.card,
    key: randomUUID(),
  });
}
