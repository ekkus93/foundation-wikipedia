import { tabKeyTarget } from "./tabKeys";

/** The id of a tab, and of the panel it shows. */
export const tabId = (id: string, name: string) => `${id}-tab-${name.replace(/\s+/g, "-")}`;
export const panelId = (id: string) => `${id}-panel`;

/** A row of tabs with one tab stop; arrows and Home/End choose. */
export default function TabList<T extends string>({ id, label, names, selected, onSelect }: {
  id: string;
  label: string;
  names: readonly T[];
  selected: T;
  onSelect: (name: T) => void;
}) {
  return (
    <nav className="pack-builder-tabs" role="tablist" aria-label={label} onKeyDown={(event) => {
      const target = tabKeyTarget(names, selected, event.key);
      if (target === null) return;
      event.preventDefault();
      onSelect(target);
      document.getElementById(tabId(id, target))?.focus();
    }}>
      {names.map((name) => (
        <button key={name} type="button" role="tab" id={tabId(id, name)} aria-controls={panelId(id)}
          aria-selected={selected === name} tabIndex={selected === name ? 0 : -1}
          onClick={() => onSelect(name)}>{name}</button>
      ))}
    </nav>
  );
}
