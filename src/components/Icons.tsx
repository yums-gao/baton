import type { JSX } from "preact";

interface IconProps extends JSX.SVGAttributes<SVGSVGElement> {
  size?: number;
}

function Icon({ size = 16, children, ...props }: IconProps) {
  return (
    <svg
      aria-hidden="true"
      fill="none"
      height={size}
      viewBox="0 0 24 24"
      width={size}
      {...props}
    >
      {children}
    </svg>
  );
}

export function HighFiveMark({ size = 24, ...props }: IconProps) {
  return (
    <Icon size={size} {...props}>
      <path class="high-five-spark" d="m10 4 2-2 2 2" />
      <path class="high-five-arm" d="M7.7 13.2c1.2-.9 1.8-2.5 2.2-4.2l.5-2.1M16.3 13.2c-1.2-.9-1.8-2.5-2.2-4.2l-.5-2.1" />
      <path class="high-five-seam" d="M12 6.1v2.3" />
      <path class="high-five-feet" d="M4.8 19.3v1M8.3 19.3v1M15.7 19.3v1M19.2 19.3v1" />
      <circle class="high-five-head" cx="6.6" cy="15.6" r="4.4" />
      <circle class="high-five-head" cx="17.4" cy="15.6" r="4.4" />
      <path class="high-five-antenna" d="M6.6 11.1V9.8M17.4 11.1V9.8" />
      <circle class="high-five-spark-fill" cx="6.6" cy="9.1" r=".75" />
      <circle class="high-five-spark-fill" cx="17.4" cy="9.1" r=".75" />
      <rect class="high-five-face" x="4.25" y="14.1" width="4.7" height="2.8" rx="1.4" />
      <rect class="high-five-face" x="15.05" y="14.1" width="4.7" height="2.8" rx="1.4" />
      <path class="high-five-eyes" d="M5.4 15.8c.25-.5.65-.5.9 0M7.2 15.8c.25-.5.65-.5.9 0M16.2 15.8c.25-.5.65-.5.9 0M18 15.8c.25-.5.65-.5.9 0" />
    </Icon>
  );
}

export function SearchIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <circle cx="11" cy="11" r="6.5" stroke="currentColor" stroke-width="1.8" />
      <path d="m16 16 4 4" stroke="currentColor" stroke-linecap="round" stroke-width="1.8" />
    </Icon>
  );
}

export function RefreshIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M19 8a7.5 7.5 0 1 0 .2 7.5" stroke="currentColor" stroke-linecap="round" stroke-width="1.8" />
      <path d="M19 4v4h-4" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" />
    </Icon>
  );
}

export function SettingsIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <circle cx="12" cy="12" r="3" stroke="currentColor" stroke-width="1.8" />
      <path
        d="M19.4 13a7.5 7.5 0 0 0 0-2l2-1.6-2-3.4-2.5 1a7.5 7.5 0 0 0-1.7-1l-.4-2.7h-4l-.4 2.7a7.5 7.5 0 0 0-1.7 1l-2.5-1-2 3.4 2 1.6a7.5 7.5 0 0 0 0 2l-2 1.6 2 3.4 2.5-1a7.5 7.5 0 0 0 1.7 1l.4 2.7h4l.4-2.7a7.5 7.5 0 0 0 1.7-1l2.5 1 2-3.4-2-1.6Z"
        stroke="currentColor"
        stroke-linecap="round"
        stroke-linejoin="round"
        stroke-width="1.6"
      />
    </Icon>
  );
}

export function ArrowIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M5 12h13M14 7l5 5-5 5" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" />
    </Icon>
  );
}

export function FolderIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M3.5 6.5h6l2 2H20.5v9a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2Z" stroke="currentColor" stroke-linejoin="round" stroke-width="1.7" />
    </Icon>
  );
}

export function CheckIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="m5 12.5 4.2 4.2L19 7" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" />
    </Icon>
  );
}

export function WarningIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M12 3.5 21 20H3Z" stroke="currentColor" stroke-linejoin="round" stroke-width="1.7" />
      <path d="M12 9v5M12 17.2v.1" stroke="currentColor" stroke-linecap="round" stroke-width="1.8" />
    </Icon>
  );
}

export function CopyIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <rect height="12" rx="2" stroke="currentColor" stroke-width="1.7" width="11" x="8" y="8" />
      <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h2" stroke="currentColor" stroke-width="1.7" />
    </Icon>
  );
}

export function CloseIcon(props: IconProps) {
  return (
    <Icon {...props}>
      <path d="M6 6 18 18M18 6 6 18" stroke="currentColor" stroke-linecap="round" stroke-width="1.8" />
    </Icon>
  );
}

export function Spinner({ size = 14 }: { size?: number }) {
  return (
    <span
      class="spinner"
      aria-hidden="true"
      style={`width:${size}px;height:${size}px`}
    />
  );
}
