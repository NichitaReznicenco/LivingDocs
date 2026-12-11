// Menu items and their prices in roubles.

export type MenuItem = {
  id: string;
  name: string;
  price: number;
};

export const MENU: MenuItem[] = [
  { id: "espresso", name: "Эспрессо", price: 150 },
  { id: "cappuccino", name: "Капучино", price: 220 },
  { id: "latte", name: "Латте", price: 240 },
  { id: "cheesecake", name: "Чизкейк", price: 280 },
];

export function priceOf(id: string): number {
  const item = MENU.find((entry) => entry.id === id);
  if (!item) throw new Error(`Нет такой позиции: ${id}`);
  return item.price;
}
