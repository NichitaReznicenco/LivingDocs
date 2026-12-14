// Delivery of an order to the guest's address, with a fee by distance.

import type { Order } from "./orders";

const FEE_PER_KM = 40;

export type Delivery = { orderId: number; address: string; fee: number };

export function deliver(order: Order, address: string, distanceKm: number): Delivery {
  return { orderId: order.id, address, fee: Math.ceil(distanceKm) * FEE_PER_KM };
}
