import { cn } from "@/lib/utils";
import {
  resolveAgentAvatar,
  resolveAgentColor,
  useAgentAvatarVersion,
} from "@/lib/agentAvatars";

const sizeClasses = {
  xs: "w-4 h-4",
  sm: "w-5 h-5",
  md: "w-7 h-7",
  lg: "w-9 h-9",
} as const;

const imgPaddingClasses = {
  xs: "p-0.5",
  sm: "p-0.5",
  md: "p-1",
  lg: "p-1.5",
} as const;

export function AgentAvatar({
  name,
  role,
  tier,
  size = "md",
  className,
}: {
  name: string;
  role?: string | null;
  tier?: string | null;
  size?: keyof typeof sizeClasses;
  className?: string;
}) {
  useAgentAvatarVersion();
  const avatar = resolveAgentAvatar(name, role, tier);
  const color = resolveAgentColor(name, role);

  return (
    <span
      title={`${name} (${avatar.label})`}
      className={cn(
        "inline-flex items-center justify-center rounded-full border shrink-0 overflow-hidden",
        color.bgClass,
        color.borderClass,
        sizeClasses[size],
        imgPaddingClasses[size],
        className,
      )}
    >
      <img
        src={avatar.src}
        alt={avatar.label}
        className="w-full h-full object-contain"
        loading="lazy"
      />
    </span>
  );
}
