import "./CommandEditor.css";

const MIN_ROWS = 4;
const MAX_ROWS = 25;

/** Multiline command input. Enter runs the command, Shift+Enter adds a line. */
export function CommandEditor({
  value,
  onChange,
  onSubmit,
}: {
  value: string;
  onChange: (value: string) => void;
  onSubmit: (value: string) => void;
}) {
  const rows = Math.min(MAX_ROWS, Math.max(MIN_ROWS, value.split("\n").length));

  return (
    <div className="command-editor">
      <textarea
        autoFocus
        rows={rows}
        placeholder="Easily enter multiline commands here"
        className="command-editor-input"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            onSubmit(value);
          }
        }}
      />
      <div className="command-editor-hint">Enter to run · Shift+Enter for a new line</div>
    </div>
  );
}
