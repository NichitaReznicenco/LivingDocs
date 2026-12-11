// Discount for regular guests.

const REGULAR_AFTER_ORDERS = 3;
const REGULAR_DISCOUNT = 0.15;

export function discountFor(previousOrders: number, sum: number): number {
  if (previousOrders < REGULAR_AFTER_ORDERS) return 0;
  return Math.round(sum * REGULAR_DISCOUNT);
}
