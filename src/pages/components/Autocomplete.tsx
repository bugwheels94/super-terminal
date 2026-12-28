import { useMemo } from "react";
import { useCombobox, UseComboboxState, UseComboboxStateChangeOptions } from "downshift";
import "./Autocomplete.css";

export type AutocompleteOption = {
  value: string;
  /** Shown next to the value and searched as well, e.g. `user@hostname`. */
  description?: string;
};

const MAX_OPTIONS = 50;

/** Keep the typed text when the menu closes (Escape, blur); downshift would clear or replace it. */
function stateReducer(
  state: UseComboboxState<AutocompleteOption>,
  { type, changes }: UseComboboxStateChangeOptions<AutocompleteOption>,
) {
  switch (type) {
    case useCombobox.stateChangeTypes.InputKeyDownEscape:
    case useCombobox.stateChangeTypes.InputBlur:
      return { ...changes, inputValue: state.inputValue, selectedItem: state.selectedItem };
    // Forget the selection so the same suggestion can be picked again.
    case useCombobox.stateChangeTypes.InputKeyDownEnter:
    case useCombobox.stateChangeTypes.ItemClick:
      return { ...changes, selectedItem: null };
    default:
      return changes;
  }
}

/**
 * Text input with suggestions. Any text can be typed; picking a suggestion fills it in.
 * The list opens on focus, so the suggestions can be browsed without typing.
 */
export function Autocomplete({
  value,
  onChange,
  options,
  placeholder,
  required,
  autoFocus,
}: {
  value: string;
  onChange: (value: string) => void;
  options: AutocompleteOption[];
  placeholder?: string;
  required?: boolean;
  autoFocus?: boolean;
}) {
  const items = useMemo(() => {
    const query = value.trim().toLowerCase();
    const matches = query
      ? options.filter(
          (o) =>
            o.value !== value &&
            (o.value.toLowerCase().includes(query) || o.description?.toLowerCase().includes(query)),
        )
      : options;
    return matches.slice(0, MAX_OPTIONS);
  }, [options, value]);

  const { isOpen, highlightedIndex, getMenuProps, getInputProps, getItemProps, openMenu } =
    useCombobox<AutocompleteOption>({
      items,
      inputValue: value,
      itemToString: (item) => item?.value ?? "",
      stateReducer,
      // Typing goes through the input's onChange (synchronous); here only picked suggestions.
      onInputValueChange: ({ inputValue, type }) => {
        if (
          type === useCombobox.stateChangeTypes.InputKeyDownEnter ||
          type === useCombobox.stateChangeTypes.ItemClick
        ) {
          onChange(inputValue ?? "");
        }
      },
    });

  const showMenu = isOpen && items.length > 0;

  return (
    <div className="autocomplete">
      <input
        {...getInputProps({
          placeholder,
          required,
          autoFocus,
          autoComplete: "off",
          spellCheck: false,
          onChange: (e) => onChange((e.target as HTMLInputElement).value),
          onFocus: () => {
            if (!isOpen) openMenu();
          },
        })}
      />
      <ul {...getMenuProps()} className={showMenu ? "autocomplete-menu" : "autocomplete-menu hidden"}>
        {showMenu &&
          items.map((item, index) => (
            <li
              key={item.value}
              {...getItemProps({ item, index })}
              className={index === highlightedIndex ? "highlighted" : undefined}
            >
              <span className="autocomplete-value">{item.value}</span>
              {item.description && <span className="autocomplete-description">{item.description}</span>}
            </li>
          ))}
      </ul>
    </div>
  );
}

export default Autocomplete;
