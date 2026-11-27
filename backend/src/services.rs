//! Pure business logic: unit conversion, weighted-average COGS, credit instalment allocation.
//! Kept out of the handlers so it can be tested without a database.

/// Convert a sales-unit qty to base units. 1 bal (factor 1000) = 1000 pieces.
pub fn to_base(qty: i64, factor_to_base: i64) -> i64 {
    qty * factor_to_base
}

/// Weighted-average COGS (moving average), cost in rupiah x100 per base unit.
/// Old stock zero or negative: take the incoming cost as is.
pub fn moving_average(
    stock_base: i64,
    avg_cost_x100: i64,
    in_qty_base: i64,
    in_cost_x100: i64,
) -> i64 {
    if in_qty_base <= 0 {
        return avg_cost_x100;
    }
    if stock_base <= 0 {
        return in_cost_x100;
    }
    let total_value = stock_base as i128 * avg_cost_x100 as i128
        + in_qty_base as i128 * in_cost_x100 as i128;
    let total_qty = stock_base as i128 + in_qty_base as i128;
    (total_value / total_qty) as i64
}

/// Purchase price per sales unit (rupiah) into cost per base unit x100.
/// Example: a 25,000 g sack of flour at Rp 310,000 -> 1240 (Rp 12.40/gram).
pub fn cost_per_base_x100(total_price: i64, qty_base: i64) -> i64 {
    if qty_base == 0 {
        return 0;
    }
    (total_price as i128 * 100 / qty_base as i128) as i64
}

/// Allocate a credit payment to the oldest invoices first (FIFO).
/// `outstanding` = (invoice id, remaining debt), already ordered oldest first.
/// Returns (invoice id, amount paid) and the money left unallocated.
pub fn allocate_credit_payment<T: Copy>(
    amount: i64,
    outstanding: &[(T, i64)],
) -> (Vec<(T, i64)>, i64) {
    let mut left = amount;
    let mut out = Vec::new();
    for (id, owed) in outstanding {
        if left <= 0 {
            break;
        }
        let pay = left.min(*owed);
        if pay > 0 {
            out.push((*id, pay));
            left -= pay;
        }
    }
    (out, left)
}

/// Line total after the per-item discount.
pub fn line_total(qty: i64, unit_price: i64, discount: i64) -> i64 {
    (qty * unit_price - discount).max(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn konversi_satuan() {
        // Criterion M1: one bal of bags = 1,000 pieces, 250 g of sprinkles = 250 g.
        assert_eq!(to_base(1, 1000), 1000);
        assert_eq!(to_base(3, 50), 150);
        assert_eq!(to_base(250, 1), 250);
    }

    #[test]
    fn hpp_rata_rata_tertimbang() {
        // 100 pieces @ Rp 100 (10000 x100), 100 pieces in @ Rp 200 -> Rp 150.
        assert_eq!(moving_average(100, 10_000, 100, 20_000), 15_000);
        // Opening stock zero -> take the incoming cost.
        assert_eq!(moving_average(0, 0, 50, 12_400), 12_400);
        // No goods in -> unchanged.
        assert_eq!(moving_average(10, 500, 0, 999), 500);
    }

    #[test]
    fn biaya_per_gram_tidak_hilang_karena_pembulatan() {
        // PRD risk: flour at Rp 310,000 per 25 kg sack = Rp 12.4/gram -> 1240.
        assert_eq!(cost_per_base_x100(310_000, 25_000), 1240);
    }

    #[test]
    fn cicilan_kasbon_ke_nota_tertua() {
        let nota = [(1, 50_000i64), (2, 30_000), (3, 20_000)];
        let (alloc, sisa) = allocate_credit_payment(60_000, &nota);
        assert_eq!(alloc, vec![(1, 50_000), (2, 10_000)]);
        assert_eq!(sisa, 0);
        // Paying more than the total debt -> there is change.
        let (alloc, sisa) = allocate_credit_payment(120_000, &nota);
        assert_eq!(alloc.iter().map(|a| a.1).sum::<i64>(), 100_000);
        assert_eq!(sisa, 20_000);
    }

    #[test]
    fn total_baris_tidak_pernah_negatif() {
        assert_eq!(line_total(2, 5_000, 1_000), 9_000);
        assert_eq!(line_total(1, 5_000, 9_000), 0);
    }
}
