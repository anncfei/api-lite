import { useMemo } from "react";
import CodeMirror from "@uiw/react-codemirror";
import { json } from "@codemirror/lang-json";
import { javascript } from "@codemirror/lang-javascript";
import { xml } from "@codemirror/lang-xml";
import { html } from "@codemirror/lang-html";
import { oneDark } from "@codemirror/theme-one-dark";
import { useAppStore } from "../store";

interface CodeEditorProps {
  value: string;
  onChange?: (value: string) => void;
  language?: string;
  readOnly?: boolean;
  placeholder?: string;
  minHeight?: string;
  maxHeight?: string;
  className?: string;
}

export function CodeEditor({
  value,
  onChange,
  language = "text",
  readOnly = false,
  placeholder,
  minHeight,
  maxHeight,
  className,
}: CodeEditorProps) {
  const theme = useAppStore((state) => state.settings.theme);
  const dark = theme !== "light";
  const extensions = useMemo(() => {
    if (language === "json") return [json()];
    if (language === "javascript" || language === "js") return [javascript()];
    if (language === "xml") return [xml()];
    if (language === "html") return [html()];
    return [];
  }, [language]);
  return (
    <div className={`code-editor h-full min-h-0 ${className ?? ""}`} style={{ minHeight, maxHeight }}>
      <CodeMirror
        value={value}
        height="100%"
        theme={dark ? oneDark : "light"}
        extensions={extensions}
        editable={!readOnly}
        readOnly={readOnly}
        placeholder={placeholder}
        onChange={(next) => onChange?.(next)}
        basicSetup={{
          lineNumbers: true,
          foldGutter: true,
          highlightActiveLine: true,
          highlightActiveLineGutter: true,
          autocompletion: false,
          bracketMatching: true,
          closeBrackets: true,
          indentOnInput: true,
          tabSize: 2,
        }}
        style={{ height: "100%", minHeight, maxHeight }}
      />
    </div>
  );
}
