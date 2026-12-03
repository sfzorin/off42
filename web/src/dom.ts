// DOM helpers shared by the page (main.ts) and the label app (lbl42.ts).

type Props<K extends keyof HTMLElementTagNameMap> = Partial<Omit<HTMLElementTagNameMap[K], 'dataset' | 'role'>> & {
  dataset?: Record<string, string>; role?: string; aria?: Record<string, string>;
};

export type Child = Node | string | false | null | undefined;

/** An element with properties, `data-*`, a role, `aria-*` attributes and children (falsy children are skipped). */
export function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Props<K> = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
  const { dataset, role, aria, ...rest } = props;
  const node = Object.assign(document.createElement(tag), rest);
  if (dataset) Object.assign(node.dataset, dataset);
  if (role) node.setAttribute('role', role);
  if (aria) for (const [k, v] of Object.entries(aria)) node.setAttribute(`aria-${k}`, v);
  node.append(...children.filter((c): c is Node | string => c !== false && c !== null && c !== undefined));
  return node;
}
