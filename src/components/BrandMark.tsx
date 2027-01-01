/**
 * P3.17.3 — the small DocuPro mark for the toolbar (design D7).
 *
 * Explicit brand colours, not `currentColor`, so the mark is the same icon in light and dark
 * themes. The accessible label is the product name the visible toolbar text used to carry.
 */
export function BrandMark({
  label = "DocuPro",
  size = 18,
}: {
  label?: string;
  size?: number;
}) {
  return (
    <svg
      className="brand-mark"
      role="img"
      aria-label={label}
      width={size}
      height={size}
      viewBox="0 0 512 512"
      xmlns="http://www.w3.org/2000/svg"
    >
      <defs>
        <linearGradient id="docupro-mark-tile" gradientUnits="userSpaceOnUse" x1="256" y1="12" x2="256" y2="500">
          <stop offset="0" stopColor="#0F5BD8" />
          <stop offset="1" stopColor="#0040B8" />
        </linearGradient>
      </defs>
      <rect x="12" y="22" width="488" height="488" rx="112" fill="#00307A" />
      <rect x="12" y="12" width="488" height="488" rx="112" fill="#3D7DE6" />
      <rect x="26" y="26" width="460" height="460" rx="99" fill="url(#docupro-mark-tile)" />
      <path
        d="M92 356 C150 438 292 452 408 356 C438 332 458 300 470 258 C462 312 436 362 392 396 C284 470 160 462 92 356 Z"
        fill="#FCA80A"
      />
      <path
        d="M166 112 Q166 92 186 92 L314 92 L372 150 L372 404 Q372 424 352 424 L186 424 Q166 424 166 404 Z"
        fill="#EAF1FF"
      />
      <path
        d="M158 104 Q158 84 178 84 L306 84 L364 142 L364 396 Q364 416 344 416 L178 416 Q158 416 158 396 Z"
        fill="#FFFFFF"
      />
      <path d="M306 84 L364 142 L328 142 Q306 142 306 120 Z" fill="#D6E4FF" />
      <rect x="194" y="196" width="134" height="14" rx="7" fill="#C4D6FF" />
      <rect x="194" y="232" width="104" height="14" rx="7" fill="#C4D6FF" />
      <rect x="194" y="268" width="122" height="14" rx="7" fill="#C4D6FF" />
      <path d="M360 414 L320 350 L344 262 L378 262 L402 350 Z" fill="#FFFFFF" />
      <path d="M360 414 L374 360 L390 350 L402 350 Z" fill="#D6E4FF" />
      <circle cx="360" cy="332" r="12" fill="#0040B8" />
      <path d="M356 344 L364 344 L364 410 L360 414 L356 410 Z" fill="#0040B8" />
      <path
        d="M170 372 C230 408 322 410 386 364 L398 382 C330 434 224 430 158 386 Z"
        fill="#FCA80A"
      />
    </svg>
  );
}
