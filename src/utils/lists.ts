/** Pure helpers for updating cached lists without mutating them. */

export type WithId = { id: number };

/** Matches items with this id. */
export const byId =
	(id: number) =>
	(item: WithId): boolean =>
		item.id === id;

/** `list` plus `item`, unless an equal item is already there. */
export function appendUnique<T>(list: readonly T[], item: T, same: (a: T, b: T) => boolean = Object.is): T[] {
	return list.some((x) => same(x, item)) ? [...list] : [...list, item];
}

export function removeWhere<T>(list: readonly T[], matches: (item: T) => boolean): T[] {
	return list.filter((x) => !matches(x));
}

export function replaceWhere<T>(list: readonly T[], matches: (item: T) => boolean, next: (item: T) => T): T[] {
	return list.map((x) => (matches(x) ? next(x) : x));
}
