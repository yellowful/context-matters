export function formatNumber(value: number | null): string {
  return value == null ? "—" : new Intl.NumberFormat("zh-TW").format(value);
}

export function formatPercent(value: number | null): string {
  return value == null ? "未知" : `${value.toFixed(1)}%`;
}

export function formatTime(value: string | null): string {
  if (!value) return "尚無回報";
  const date = new Date(value);
  return Number.isNaN(date.valueOf()) ? value : new Intl.DateTimeFormat("zh-TW", {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(date);
}

