// The few signs the panel uses, drawn for it on one grid of 20 by 20: solid
// shapes, or lines 2 wide with round ends.
const LINE = 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'
const ICONS = {
  settings: '<path fill-rule="evenodd" d="M7.50 3.61Q8.38 3.24 8.55 2.31L8.58 2.12Q8.75 1.19 9.70 1.19L10.30 1.19Q11.25 1.19 11.42 2.12L11.45 2.31Q11.62 3.24 12.50 3.61L12.75 3.71Q13.63 4.07 14.41 3.53L14.56 3.43Q15.34 2.88 16.02 3.55L16.45 3.98Q17.12 4.66 16.57 5.44L16.47 5.59Q15.93 6.37 16.29 7.25L16.39 7.50Q16.76 8.38 17.69 8.55L17.88 8.58Q18.81 8.75 18.81 9.70L18.81 10.30Q18.81 11.25 17.88 11.42L17.69 11.45Q16.76 11.62 16.39 12.50L16.29 12.75Q15.93 13.63 16.47 14.41L16.57 14.56Q17.12 15.34 16.45 16.02L16.02 16.45Q15.34 17.12 14.56 16.57L14.41 16.47Q13.63 15.93 12.75 16.29L12.50 16.39Q11.62 16.76 11.45 17.69L11.42 17.88Q11.25 18.81 10.30 18.81L9.70 18.81Q8.75 18.81 8.58 17.88L8.55 17.69Q8.38 16.76 7.50 16.39L7.25 16.29Q6.37 15.93 5.59 16.47L5.44 16.57Q4.66 17.12 3.98 16.45L3.55 16.02Q2.88 15.34 3.43 14.56L3.53 14.41Q4.07 13.63 3.71 12.75L3.61 12.50Q3.24 11.62 2.31 11.45L2.12 11.42Q1.19 11.25 1.19 10.30L1.19 9.70Q1.19 8.75 2.12 8.58L2.31 8.55Q3.24 8.38 3.61 7.50L3.71 7.25Q4.07 6.37 3.53 5.59L3.43 5.44Q2.88 4.66 3.55 3.98L3.98 3.55Q4.66 2.88 5.44 3.43L5.59 3.53Q6.37 4.07 7.25 3.71ZM10 7.25a2.75 2.75 0 1 0 .01 0Z"/>',
  back: `<path ${LINE} d="M12.250 4.250L6.500 10L12.250 15.750"/>`,
  next: `<path ${LINE} d="M8 5L13 10L8 15"/>`,
  open: `<path ${LINE} d="M6 14L14 6M7.500 6H14V12.500"/>`,
  warning: '<path fill-rule="evenodd" d="M10 1.500a8.500 8.500 0 1 0 .01 0ZM8.900 5.900a1.100 1.100 0 0 1 2.200 0l-.25 4.900a.85 .85 0 0 1-1.700 0ZM10 12.800a1.150 1.150 0 1 1-.01 0Z"/>',
  busy: Array.from({ length: 8 }, (_, i) => `<path ${LINE} opacity="${((i + 2) / 9).toFixed(2)}" transform="rotate(${i * 45} 10 10)" d="M10 2.500V5.750"/>`).join(''),
}
const icon = name => `<svg class="i i-${name}" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true">${ICONS[name]}</svg>`

/// A mouse pointer as it looks on that system.
const pointer = os => `<svg class="pointer ${os}" viewBox="0 0 24 24" aria-hidden="true"><path d="M5.500 2.500V19.200L9.600 15.300L12.300 21.400L15.300 20.100L12.600 14.100H18Z"/></svg>`
