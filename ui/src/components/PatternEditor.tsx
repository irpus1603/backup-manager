interface Props {
  patterns: string[];
  onChange: (patterns: string[]) => void;
}

export default function PatternEditor({ patterns, onChange }: Props) {
  return (
    <textarea
      className="patterns"
      rows={8}
      spellCheck={false}
      value={patterns.join("\n")}
      placeholder="One ignore pattern per line (gitignore syntax)"
      onChange={(e) => onChange(e.target.value.split("\n"))}
    />
  );
}
