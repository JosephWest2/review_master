export interface Order {
  id: string;
  email: string;
  card: string;
  /** In cents. */
  total: number;
  paidAt?: string;
}

const orders = new Map<string, Order>();

/** Keeps the order, in place of an older one with the same id. */
export async function saveOrder(order: Order) {
  orders.set(order.id, order);
}

export async function findOrder(id: string) {
  return orders.get(id);
}
