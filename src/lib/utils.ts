import { clsx } from "clsx";
import { twMerge } from "tailwind-merge";

export type ClassValue = string | number | null | undefined | false;

/**
 * 合併 Tailwind class（shadcn-svelte 慣例寫法）：後面的衝突項會覆蓋前面的。
 */
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs));
}
