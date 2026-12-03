import {
  forwardRef,
  type ButtonHTMLAttributes,
  type InputHTMLAttributes,
  type ReactNode,
  type SelectHTMLAttributes,
} from "react";
import { ChevronDown, X } from "lucide-react";
import { cn } from "@/lib/utils";

type ButtonVariant = "primary" | "secondary" | "ghost" | "crimson-tint" | "destructive";
type ButtonSize = "xs" | "sm" | "md";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  loading?: boolean;
}

const buttonVariants: Record<ButtonVariant, string> = {
  primary: "bg-brand text-text-inverse hover:bg-brand-hover active:bg-brand-active shadow-sm",
  secondary: "bg-bg-raised text-text-primary border border-border-strong hover:bg-bg-elevated",
  ghost: "text-text-secondary hover:bg-bg-raised hover:text-text-primary",
  "crimson-tint":
    "bg-crimson-deep text-accent-pink border border-border-crimson hover:bg-crimson-deep/80",
  destructive: "bg-error-subtle text-error border border-error/40 hover:bg-error/20",
};

const buttonSizes: Record<ButtonSize, string> = {
  xs: "h-7 px-2.5 text-xs gap-1",
  sm: "h-8 px-3 text-xs gap-1.5",
  md: "h-9 px-4 text-sm gap-2",
};

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(
  ({ variant = "primary", size = "md", loading, className, disabled, children, ...props }, ref) => (
    <button
      ref={ref}
      disabled={disabled || loading}
      className={cn(
        "inline-flex items-center justify-center font-medium rounded-md",
        "transition-[transform,background-color,border-color,color] duration-150",
        "active:scale-95",
        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand focus-visible:ring-offset-2 focus-visible:ring-offset-bg-base",
        "disabled:opacity-50 disabled:cursor-not-allowed disabled:pointer-events-none",
        buttonVariants[variant],
        buttonSizes[size],
        className,
      )}
      {...props}
    >
      {children}
    </button>
  ),
);
Button.displayName = "Button";

interface IconButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  tone?: "neutral" | "accent" | "danger";
}

const iconButtonTones = {
  neutral: "text-text-muted hover:text-text-primary hover:bg-bg-elevated",
  accent: "text-text-muted hover:text-accent-pink hover:bg-bg-elevated",
  danger: "text-text-muted hover:text-error hover:bg-error-subtle",
};

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(
  ({ tone = "neutral", className, type = "button", children, ...props }, ref) => (
    <button
      ref={ref}
      type={type}
      className={cn(
        "inline-flex items-center justify-center p-1.5 rounded-md",
        "transition-[transform,background-color,color] duration-150 active:scale-95",
        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
        "disabled:opacity-50 disabled:cursor-not-allowed disabled:pointer-events-none",
        iconButtonTones[tone],
        className,
      )}
      {...props}
    >
      {children}
    </button>
  ),
);
IconButton.displayName = "IconButton";

interface InputProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "prefix"> {
  label?: string;
  error?: string;
  hint?: string;
  prefixIcon?: ReactNode;
}

export const Input = forwardRef<HTMLInputElement, InputProps>(
  ({ label, error, hint, prefixIcon, className, id, ...props }, ref) => {
    const inputId = id ?? label?.toLowerCase().replace(/\s+/g, "-");
    return (
      <div className="flex flex-col gap-1">
        {label && (
          <label htmlFor={inputId} className="text-xs font-medium text-text-secondary">
            {label}
          </label>
        )}
        <div className="relative">
          {prefixIcon && (
            <span className="absolute left-2.5 top-1/2 -translate-y-1/2 text-text-muted">
              {prefixIcon}
            </span>
          )}
          <input
            ref={ref}
            id={inputId}
            className={cn(
              "w-full h-9 rounded-md border bg-bg-base px-3 text-xs text-text-primary",
              "placeholder:text-text-muted transition-[border-color] duration-150",
              "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
              "disabled:opacity-50 disabled:cursor-not-allowed disabled:bg-bg-subtle",
              error ? "border-error" : "border-border-strong hover:border-text-muted",
              prefixIcon && "pl-8",
              className,
            )}
            {...props}
          />
        </div>
        {error && <p className="text-xs text-error">{error}</p>}
        {hint && !error && <p className="text-xs text-text-muted">{hint}</p>}
      </div>
    );
  },
);
Input.displayName = "Input";

interface SelectProps extends SelectHTMLAttributes<HTMLSelectElement> {
  label?: string;
}

export const Select = forwardRef<HTMLSelectElement, SelectProps>(
  ({ label, className, id, children, ...props }, ref) => {
    const selectId = id ?? label?.toLowerCase().replace(/\s+/g, "-");
    return (
      <div className="relative inline-flex items-center">
        {label && (
          <label htmlFor={selectId} className="sr-only">
            {label}
          </label>
        )}
        <select
          ref={ref}
          id={selectId}
          className={cn(
            "appearance-none h-8 rounded-md border border-border-strong bg-bg-base pl-2.5 pr-7 text-xs font-mono text-text-secondary",
            "hover:border-text-muted transition-[border-color,color] duration-150",
            "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
            "disabled:opacity-50 disabled:cursor-not-allowed",
            className,
          )}
          {...props}
        >
          {children}
        </select>
        <ChevronDown className="w-3.5 h-3.5 text-text-muted pointer-events-none absolute right-2" />
      </div>
    );
  },
);
Select.displayName = "Select";

type BadgeVariant = "neutral" | "crimson" | "pink" | "success" | "warning" | "error" | "info";

const badgeVariants: Record<BadgeVariant, string> = {
  neutral: "bg-bg-elevated text-text-secondary border border-border",
  crimson: "bg-crimson-deep text-accent-pink border border-border-crimson",
  pink: "bg-accent-pink-subtle text-accent-pink border border-accent-pink/30",
  success: "bg-success-subtle text-success border border-success/30",
  warning: "bg-warning-subtle text-warning border border-warning/30",
  error: "bg-error-subtle text-error border border-error/30",
  info: "bg-info-subtle text-info border border-info/30",
};

export function Badge({
  variant = "neutral",
  className,
  children,
}: {
  variant?: BadgeVariant;
  className?: string;
  children: ReactNode;
}) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 px-2 py-0.5 rounded-sm text-xs font-medium font-mono",
        badgeVariants[variant],
        className,
      )}
    >
      {children}
    </span>
  );
}

const bannerTones = {
  error: "text-error bg-error-subtle border-error/30",
  success: "text-success bg-success-subtle border-success/30",
  warning: "text-warning bg-warning-subtle border-warning/30",
};

export function AlertBanner({
  tone = "error",
  message,
  onDismiss,
  className,
}: {
  tone?: "error" | "success" | "warning";
  message: string;
  onDismiss?: () => void;
  className?: string;
}) {
  return (
    <div
      role={tone === "error" ? "alert" : "status"}
      className={cn(
        "flex items-center justify-between gap-2 text-xs border rounded-md px-3 py-2",
        bannerTones[tone],
        className,
      )}
    >
      <span>{message}</span>
      {onDismiss && (
        <IconButton
          tone={tone === "error" ? "danger" : "neutral"}
          onClick={onDismiss}
          aria-label="Dismiss notice"
        >
          <X className="w-3.5 h-3.5" />
        </IconButton>
      )}
    </div>
  );
}

export function Tabs({
  items,
  activeId,
  onChange,
}: {
  items: { id: string; label: string; count?: number }[];
  activeId: string;
  onChange: (id: string) => void;
}) {
  return (
    <div role="tablist" className="flex items-center gap-1 border-b border-border px-4 overflow-x-auto">
      {items.map((tab, idx) => {
        const active = tab.id === activeId;
        return (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={active}
            onClick={() => onChange(tab.id)}
            onKeyDown={(e) => {
              if (e.key === "ArrowRight") {
                onChange(items[(idx + 1) % items.length].id);
              } else if (e.key === "ArrowLeft") {
                onChange(items[(idx - 1 + items.length) % items.length].id);
              }
            }}
            className={cn(
              "relative shrink-0 px-3 py-2.5 text-xs font-medium rounded-t-sm",
              "transition-colors duration-150",
              "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-brand",
              active ? "text-text-primary" : "text-text-muted hover:text-text-secondary",
            )}
          >
            <span>{tab.label}</span>
            {typeof tab.count === "number" && (
              <span className="ml-1.5 font-mono text-xs text-text-muted tabular-nums">
                {tab.count}
              </span>
            )}
            {active && <span className="absolute inset-x-0 bottom-0 h-0.5 bg-brand" />}
          </button>
        );
      })}
    </div>
  );
}

export function EmptyState({
  icon,
  title,
  description,
  action,
}: {
  icon: ReactNode;
  title: string;
  description?: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-center justify-center py-12 px-4 text-center">
      <div className="w-10 h-10 rounded-md bg-bg-raised border border-border flex items-center justify-center text-text-muted mb-3">
        {icon}
      </div>
      <h3 className="text-sm font-semibold text-text-primary mb-1 leading-tight tracking-tight">
        {title}
      </h3>
      {description && <p className="text-xs text-text-muted max-w-sm mb-4 leading-relaxed">{description}</p>}
      {action}
    </div>
  );
}

export function Skeleton({ className }: { className?: string }) {
  return <div className={cn("animate-pulse rounded-md bg-bg-raised", className)} />;
}
