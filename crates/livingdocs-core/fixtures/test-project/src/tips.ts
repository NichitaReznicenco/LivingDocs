// Tips the guest leaves to the barista, added on top of the order.

export function withTip(total: number, percent: number): number {
  return Math.round(total * (1 + percent / 100));
}
