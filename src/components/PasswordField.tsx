import { useEffect, useState, type InputHTMLAttributes } from 'react';

type Props = Omit<InputHTMLAttributes<HTMLInputElement>, 'type'>;

/** Stable reveal control: independent of WebView's transient native eye. */
export function PasswordField({ className = '', ...props }: Props) {
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    const hide = () => setVisible(false);
    window.addEventListener('blur', hide);
    document.addEventListener('visibilitychange', hide);
    return () => {
      window.removeEventListener('blur', hide);
      document.removeEventListener('visibilitychange', hide);
    };
  }, []);
  return (
    <div className="password-field">
      <input
        {...props}
        className={`${className} password-field-input`}
        type={visible ? 'text' : 'password'}
        spellCheck={false}
        autoCapitalize="none"
        autoCorrect="off"
      />
      <button
        type="button"
        className="password-field-toggle"
        disabled={props.disabled}
        aria-label={`${visible ? '隐藏' : '显示'}${props['aria-label'] ?? '口令'}`}
        aria-pressed={visible}
        onClick={() => setVisible((v) => !v)}
      >
        {visible ? '隐藏' : '显示'}
      </button>
    </div>
  );
}
