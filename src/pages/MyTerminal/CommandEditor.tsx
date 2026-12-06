import { useMemo } from "react";
import { useCombobox, UseComboboxState, UseComboboxStateChangeOptions } from "downshift";
import "./CommandEditor.css";

const MIN_ROWS = 4;
const MAX_ROWS = 25;

/** Keep what the user typed when the menu closes (Escape, blur); downshift would clear or replace it. */
function stateReducer(
  state: UseComboboxState<string>,
  { type, changes }: UseComboboxStateChangeOptions<string>,
) {
  switch (type) {
    case useCombobox.stateChangeTypes.InputKeyDownEscape:
    case useCombobox.stateChangeTypes.InputBlur:
      return { ...changes, inputValue: state.inputValue, selectedItem: state.selectedItem };
    // Picking a suggestion puts it in the editor; forget the selection so the same
    // suggestion can be picked again.
    case useCombobox.stateChangeTypes.InputKeyDownEnter:
    case useCombobox.stateChangeTypes.ItemClick:
      return { ...changes, selectedItem: null };
    default:
      return changes;
  }
}

/**
 * Multiline command input with suggestions from the terminal's history.
 * Enter runs the command (Shift+Enter adds a line); with a suggestion highlighted
 * (arrow keys), Enter puts that suggestion in the editor instead.
 */
export function CommandEditor({
  value,
  suggestions,
  onChange,
  onSubmit,
}: {
  value: string;
  suggestions: string[];
  /** `typed` is false when the value came from picking a suggestion. */
  onChange: (value: string, typed: boolean) => void;
  onSubmit: (value: string) => void;
}) {
  const items = useMemo(() => [...new Set(suggestions)].filter((s) => s && s !== value), [suggestions, value]);

  const { isOpen, highlightedIndex, getMenuProps, getInputProps, getItemProps, closeMenu } = useCombobox<string>({
    items,
    inputValue: value,
    itemToString: (item) => item ?? "",
    stateReducer,
    // Typing is handled by the textarea's onChange (synchronously, so fast typing isn't
    // lost); here only values coming from picking a suggestion.
    onInputValueChange: ({ inputValue, type }) => {
      if (
        type === useCombobox.stateChangeTypes.InputKeyDownEnter ||
        type === useCombobox.stateChangeTypes.ItemClick
      ) {
        onChange(inputValue ?? "", false);
      }
    },
  });

  const rows = Math.min(MAX_ROWS, Math.max(MIN_ROWS, value.split("\n").length));
  const showMenu = isOpen && items.length > 0;

  return (
    <div className="command-editor">
      <textarea
        {...getInputProps({
          autoFocus: true,
          rows,
          placeholder: "Easily enter multiline commands here",
          className: "command-editor-input",
          onChange: (e) => onChange((e.target as HTMLTextAreaElement).value, true),
          onKeyDown: (e) => {
            const native = e.nativeEvent as KeyboardEvent & { preventDownshiftDefault?: boolean };
            if (e.key === "Enter") {
              if (e.shiftKey) {
                // New line, never pick a suggestion.
                native.preventDownshiftDefault = true;
                return;
              }
              if (showMenu && highlightedIndex >= 0) return; // downshift picks the suggestion
              native.preventDownshiftDefault = true;
              e.preventDefault();
              closeMenu();
              onSubmit(value);
              return;
            }
            // In a multiline command, arrows move the caret unless suggestions are showing.
            if ((e.key === "ArrowUp" || e.key === "ArrowDown") && !showMenu && value.includes("\n")) {
              native.preventDownshiftDefault = true;
            }
          },
        })}
      />
      <ul {...getMenuProps()} className={showMenu ? "command-editor-menu" : "command-editor-menu hidden"}>
        {showMenu &&
          items.map((item, index) => (
            <li
              key={item}
              {...getItemProps({ item, index })}
              className={index === highlightedIndex ? "highlighted" : undefined}
              title={item}
            >
              {item}
            </li>
          ))}
      </ul>
      <div className="command-editor-hint">
        Enter to run · Shift+Enter for a new line · ↑/↓ to pick from history
      </div>
    </div>
  );
}
