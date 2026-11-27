/** A 32-column receipt. Built on the device so it can still print offline;
 *  same format the server produces for the WhatsApp note. */
import { rupiah } from './app.svelte';

export type ReceiptLine = { name: string; qty: number; unit: string; price: number; discount: number };
export type ReceiptData = {
  store: string;
  invoice: string;
  cashier: string;
  customer?: string | null;
  at: Date;
  lines: ReceiptLine[];
  subtotal: number;
  discount: number;
  total: number;
  payments: { method: string; amount: number }[];
};

const W = 32;
const METHOD: Record<string, string> = {
  cash: 'Tunai', transfer: 'Transfer', qris: 'QRIS', credit: 'Kasbon'
};

const center = (t: string) => t.padStart(Math.floor((W + t.length) / 2)).padEnd(W);
const row = (l: string, r: string) => l + ' '.repeat(Math.max(1, W - l.length - r.length)) + r;
const money = (v: number) => rupiah(v).replace('Rp ', '');

export function renderReceipt(d: ReceiptData): string {
  const out: string[] = [center(d.store), '-'.repeat(W), `No : ${d.invoice}`, `Kasir: ${d.cashier}`];
  if (d.customer) out.push(`Plgn : ${d.customer}`);
  out.push(
    d.at.toLocaleString('id-ID', { dateStyle: 'medium', timeStyle: 'short', timeZone: 'Asia/Jakarta' }),
    '-'.repeat(W)
  );

  for (const l of d.lines) {
    out.push(l.name);
    out.push(row(`  ${l.qty} ${l.unit} x ${money(l.price)}`, money(l.qty * l.price - l.discount)));
    if (l.discount > 0) out.push(row('  diskon', '-' + money(l.discount)));
  }

  out.push('-'.repeat(W), row('SUBTOTAL', money(d.subtotal)));
  if (d.discount > 0) out.push(row('DISKON', '-' + money(d.discount)));
  out.push(row('TOTAL', money(d.total)));
  for (const p of d.payments) out.push(row(METHOD[p.method] ?? p.method, money(p.amount)));

  const tunai = d.payments.filter((p) => p.method !== 'credit').reduce((a, p) => a + p.amount, 0);
  const tagihan = d.total - d.payments.filter((p) => p.method === 'credit').reduce((a, p) => a + p.amount, 0);
  if (tunai > tagihan) out.push(row('KEMBALI', money(tunai - tagihan)));

  out.push('-'.repeat(W), center('Terima kasih'));
  return out.join('\n');
}

export function waUrl(phone: string | null | undefined, text: string): string | null {
  const digits = (phone ?? '').replace(/[^0-9]/g, '');
  if (!digits) return null;
  const intl = digits.startsWith('0') ? '62' + digits.slice(1) : digits;
  return `https://wa.me/${intl}?text=${encodeURIComponent(text)}`;
}
