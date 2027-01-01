/**
 * P3.17.3 — the horizontal brand lockup for Settings → About (design D8).
 *
 * The wordmark uses the system UI font, as the supplied lockup does; the tile and the
 * navy/brand-blue wordmark colours match `brand/docupro-lockup.svg`.
 */
export const BRAND_TAGLINE = "Edit · Annotate · Manage Documents";

export function BrandLockup() {
  return (
    <div className="brand-lockup-figure">
      <svg
      className="brand-lockup"
      role="img"
      aria-label="DocuPro lockup"
      width="320"
      height="100"
      viewBox="0 0 1024 320"
      xmlns="http://www.w3.org/2000/svg"
    >
      <defs>
        <linearGradient id="docupro-lockup-tile" gradientUnits="userSpaceOnUse" x1="136" y1="45.63" x2="136" y2="274.38">
          <stop offset="0" stopColor="#0F5BD8" />
          <stop offset="1" stopColor="#0040B8" />
        </linearGradient>
      </defs>
      <rect x="10.14" y="23.58" width="107.23" height="107.23" rx="7.06" fill="#00307A" />
      <rect x="10.14" y="21.39" width="107.23" height="107.23" rx="7.06" fill="#3D7DE6" />
      <rect x="13.21" y="24.46" width="101.07" height="101.07" rx="6.43" fill="url(#docupro-lockup-tile)" />
      <path
        d="M 27.71 96.97 C 40.46 114.99 71.66 118.07 97.15 96.97 C 103.74 91.7 108.13 84.67 110.77 75.44 C 109.01 87.3 103.3 98.29 93.63 105.76 C 69.9 122.02 42.66 120.26 27.71 96.97 Z"
        fill="#FCA80A"
      />
      <path
        d="M 43.97 43.36 Q 43.97 38.96 48.37 38.96 L 76.49 38.96 L 89.24 51.71 L 89.24 107.52 Q 89.24 111.91 84.84 111.91 L 48.37 111.91 Q 43.97 111.91 43.97 107.52 Z"
        fill="#EAF1FF"
      />
      <path
        d="M 42.22 41.6 Q 42.22 37.21 46.61 37.21 L 74.74 37.21 L 87.48 49.95 L 87.48 105.76 Q 87.48 110.16 83.09 110.16 L 46.61 110.16 Q 42.22 110.16 42.22 105.76 Z"
        fill="#FFFFFF"
      />
      <path d="M 74.74 37.21 L 87.48 49.95 L 79.57 49.95 Q 74.74 49.95 74.74 45.12 Z" fill="#D6E4FF" />
      <rect x="50.13" y="61.82" width="29.44" height="3.08" rx="1.99" fill="#C4D6FF" />
      <rect x="50.13" y="69.73" width="22.85" height="3.08" rx="1.99" fill="#C4D6FF" />
      <rect x="50.13" y="77.64" width="26.81" height="3.08" rx="1.99" fill="#C4D6FF" />
      <path d="M 86.6 109.72 L 77.81 95.65 L 83.09 76.32 L 90.56 76.32 L 95.83 95.65 Z" fill="#FFFFFF" />
      <path d="M 86.6 109.72 L 89.68 97.85 L 93.19 95.65 L 95.83 95.65 Z" fill="#D6E4FF" />
      <circle cx="86.6" cy="91.7" r="2.64" fill="#0040B8" />
      <path d="M 85.72 94.34 L 87.48 94.34 L 87.48 108.84 L 86.6 109.72 L 85.72 108.84 Z" fill="#0040B8" />
      <path
        d="M 44.85 100.49 C 58.04 108.4 78.25 108.84 92.31 98.73 L 94.95 102.69 C 80.01 114.11 56.72 113.23 42.22 103.56 Z"
        fill="#FCA80A"
      />
      <text
        x="296"
        y="170"
        fontFamily="'Segoe UI', 'Helvetica Neue', Arial, system-ui, sans-serif"
        fontSize="132"
        fontWeight="700"
      >
        <tspan fill="#081D4E">Docu</tspan>
        <tspan fill="#005DFD">Pro</tspan>
      </text>
      </svg>
      <p className="about-tagline">{BRAND_TAGLINE}</p>
    </div>
  );
}
