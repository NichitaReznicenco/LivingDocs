// Payment of an order at the counter.

import type { Order } from "./orders";

export type Payment = { orderId: number; method: "cash"; amount: number; change: number };

export function payInCash(order: Order, given: number): Payment {
  if (given < order.total) throw new Error("Недостаточно денег");
  return { orderId: order.id, method: "cash", amount: order.total, change: given - order.total };
}
