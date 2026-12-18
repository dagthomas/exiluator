// Stand-in for "@/web/background/Prices": only the network half of the trade code uses
// it, and that half is not part of the harness.
export function usePoeninja() {
  return {
    cachedCurrencyByQuery: () => undefined,
    xchgRateCurrency: { value: undefined },
    findPriceByQuery: () => undefined,
    autoCurrency: () => undefined,
  };
}
export const displayRounding = (value: number) => String(value);
// Imported as values by sources that use them as types only.
export const DivCurrency = undefined;
export const CurrencyValue = undefined;
