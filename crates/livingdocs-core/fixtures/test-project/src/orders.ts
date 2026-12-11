// Orders kept in memory: created at the counter, moved through their statuses, shown as a queue.

import { priceOf } from "./menu";
import { discountFor } from "./discount";

export type Status = "accepted" | "preparing" | "issued";

export type Order = {
  id: number;
  guest: string;
  items: string[];
  total: number;
  status: Status;
  createdAt: Date;
};

const orders: Order[] = [];
const ordersByGuest = new Map<string, number>();

export function createOrder(guest: string, items: string[]): Order {
  const sum = items.reduce((total, id) => total + priceOf(id), 0);
  const previous = ordersByGuest.get(guest) ?? 0;
  ordersByGuest.set(guest, previous + 1);
  const order: Order = {
    id: orders.length + 1,
    guest,
    items,
    total: sum - discountFor(previous, sum),
    status: "accepted",
    createdAt: new Date(),
  };
  orders.push(order);
  return order;
}

export function moveOn(order: Order): void {
  if (order.status === "accepted") order.status = "preparing";
  else if (order.status === "preparing") order.status = "issued";
}

export function queue(): Order[] {
  return orders
    .filter((order) => order.status !== "issued")
    .sort((a, b) => a.createdAt.getTime() - b.createdAt.getTime());
}
