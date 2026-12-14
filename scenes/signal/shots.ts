// Performance edit ranges within the existing derived clips. Originals remain untouched.
/** One performance edit: a range of a derived clip, with the family (original take) and category it belongs to. */
export interface Shot {film: string; start: number; end: number; minHold: number; family: string; category: string}
export const SHOTS: Shot[]=[
 {
  "film": "c19-1",
  "start": 1.78,
  "end": 6.24,
  "minHold": 2.45,
  "family": "c19",
  "category": "water"
 },
 {
  "film": "c01-1",
  "start": 3.81,
  "end": 8.11,
  "minHold": 2.37,
  "family": "c01",
  "category": "red"
 },
 {
  "film": "c05-1",
  "start": 4.08,
  "end": 8.48,
  "minHold": 2.42,
  "family": "c05",
  "category": "detail"
 },
 {
  "film": "c34-1",
  "start": 4.67,
  "end": 9.12,
  "minHold": 2.45,
  "family": "c34",
  "category": "water"
 },
 {
  "film": "c08-1",
  "start": 4.38,
  "end": 8.78,
  "minHold": 2.42,
  "family": "c08",
  "category": "forest"
 },
 {
  "film": "c37-1",
  "start": 3.69,
  "end": 8.39,
  "minHold": 2.59,
  "family": "c37",
  "category": "rain"
 },
 {
  "film": "c12-1",
  "start": 4.72,
  "end": 8.47,
  "minHold": 2.06,
  "family": "c12",
  "category": "detail"
 },
 {
  "film": "c23-1",
  "start": 3.96,
  "end": 8.76,
  "minHold": 2.6,
  "family": "c23",
  "category": "water"
 },
 {
  "film": "c21-1",
  "start": 4.71,
  "end": 10.21,
  "minHold": 2.6,
  "family": "c21",
  "category": "light"
 },
 {
  "film": "c01-2",
  "start": 3.92,
  "end": 7.87,
  "minHold": 2.17,
  "family": "c01",
  "category": "red"
 },
 {
  "film": "c03-1",
  "start": 3.81,
  "end": 8.11,
  "minHold": 2.37,
  "family": "c03",
  "category": "red"
 },
 {
  "film": "c36-1",
  "start": 4.77,
  "end": 9.87,
  "minHold": 2.6,
  "family": "c36",
  "category": "water"
 },
 {
  "film": "c50-1",
  "start": 5.17,
  "end": 8.92,
  "minHold": 2.06,
  "family": "c50",
  "category": "detail"
 },
 {
  "film": "c13-1",
  "start": 2.76,
  "end": 7.16,
  "minHold": 2.42,
  "family": "c13",
  "category": "forest"
 },
 {
  "film": "c05-2",
  "start": 4.08,
  "end": 8.48,
  "minHold": 2.42,
  "family": "c05",
  "category": "detail"
 },
 {
  "film": "c10-2",
  "start": 4.48,
  "end": 8.54,
  "minHold": 2.23,
  "family": "c10",
  "category": "forest"
 },
 {
  "film": "c29-1",
  "start": 3.96,
  "end": 8.76,
  "minHold": 2.6,
  "family": "c29",
  "category": "water"
 },
 {
  "film": "c07-1",
  "start": 4.29,
  "end": 8.99,
  "minHold": 2.59,
  "family": "c07",
  "category": "forest"
 },
 {
  "film": "c06-2",
  "start": 4.48,
  "end": 8.54,
  "minHold": 2.23,
  "family": "c06",
  "category": "forest"
 },
 {
  "film": "c46-1",
  "start": 3.78,
  "end": 8.58,
  "minHold": 2.6,
  "family": "c46",
  "category": "water"
 },
 {
  "film": "c26-1",
  "start": 4.29,
  "end": 8.99,
  "minHold": 2.59,
  "family": "c26",
  "category": "forest"
 },
 {
  "film": "c08-2",
  "start": 4.48,
  "end": 8.54,
  "minHold": 2.23,
  "family": "c08",
  "category": "forest"
 },
 {
  "film": "c03-2",
  "start": 3.81,
  "end": 8.11,
  "minHold": 2.37,
  "family": "c03",
  "category": "red"
 },
 {
  "film": "c33-1",
  "start": 3.21,
  "end": 7.61,
  "minHold": 2.42,
  "family": "c33",
  "category": "detail"
 },
 {
  "film": "c10-1",
  "start": 4.48,
  "end": 8.54,
  "minHold": 2.23,
  "family": "c10",
  "category": "forest"
 },
 {
  "film": "c27-1",
  "start": 4.86,
  "end": 9.66,
  "minHold": 2.6,
  "family": "c27",
  "category": "water"
 },
 {
  "film": "c28-3",
  "start": 4.47,
  "end": 9.57,
  "minHold": 2.6,
  "family": "c28",
  "category": "water"
 },
 {
  "film": "c23-2",
  "start": 4.07,
  "end": 8.52,
  "minHold": 2.45,
  "family": "c23",
  "category": "water"
 },
 {
  "film": "c49-1",
  "start": 3.36,
  "end": 7.66,
  "minHold": 2.37,
  "family": "c49",
  "category": "red"
 },
 {
  "film": "c22-1",
  "start": 2.01,
  "end": 7.51,
  "minHold": 2.6,
  "family": "c22",
  "category": "light"
 },
 {
  "film": "c24-2",
  "start": 4.48,
  "end": 8.54,
  "minHold": 2.23,
  "family": "c24",
  "category": "forest"
 },
 {
  "film": "c44-1",
  "start": 4.68,
  "end": 9.08,
  "minHold": 2.42,
  "family": "c44",
  "category": "forest"
 },
 {
  "film": "c31-1",
  "start": 4.83,
  "end": 9.73,
  "minHold": 2.6,
  "family": "c31",
  "category": "coast"
 },
 {
  "film": "c26-2",
  "start": 4.48,
  "end": 8.54,
  "minHold": 2.23,
  "family": "c26",
  "category": "forest"
 },
 {
  "film": "c09-1",
  "start": 1.56,
  "end": 5.96,
  "minHold": 2.42,
  "family": "c09",
  "category": "forest"
 },
 {
  "film": "c28-2",
  "start": 4.47,
  "end": 9.57,
  "minHold": 2.6,
  "family": "c28",
  "category": "water"
 },
 {
  "film": "c38-1",
  "start": 3.43,
  "end": 7.68,
  "minHold": 2.34,
  "family": "c38",
  "category": "coast"
 },
 {
  "film": "c16-1",
  "start": 2.22,
  "end": 6.62,
  "minHold": 2.42,
  "family": "c16",
  "category": "forest"
 },
 {
  "film": "c43-1",
  "start": 3.63,
  "end": 8.53,
  "minHold": 2.6,
  "family": "c43",
  "category": "coast"
 },
 {
  "film": "c41-3",
  "start": 4.48,
  "end": 8.54,
  "minHold": 2.23,
  "family": "c41",
  "category": "forest"
 },
 {
  "film": "c02-1",
  "start": 3.36,
  "end": 7.66,
  "minHold": 2.37,
  "family": "c02",
  "category": "red"
 },
 {
  "film": "c35-1",
  "start": 2.55,
  "end": 7.45,
  "minHold": 2.6,
  "family": "c35",
  "category": "coast"
 },
 {
  "film": "c29-2",
  "start": 4.37,
  "end": 8.82,
  "minHold": 2.45,
  "family": "c29",
  "category": "water"
 },
 {
  "film": "c24-1",
  "start": 4.38,
  "end": 8.78,
  "minHold": 2.42,
  "family": "c24",
  "category": "forest"
 },
 {
  "film": "c48-1",
  "start": 0.15,
  "end": 5.65,
  "minHold": 2.6,
  "family": "c48",
  "category": "light"
 },
 {
  "film": "c37-2",
  "start": 3.58,
  "end": 7.63,
  "minHold": 2.23,
  "family": "c37",
  "category": "rain"
 },
 {
  "film": "c17-1",
  "start": 2.94,
  "end": 7.34,
  "minHold": 2.42,
  "family": "c17",
  "category": "forest"
 },
 {
  "film": "c28-1",
  "start": 4.17,
  "end": 9.27,
  "minHold": 2.6,
  "family": "c28",
  "category": "water"
 },
 {
  "film": "c41-2",
  "start": 4.48,
  "end": 8.54,
  "minHold": 2.23,
  "family": "c41",
  "category": "forest"
 },
 {
  "film": "c06-1",
  "start": 4.38,
  "end": 8.78,
  "minHold": 2.42,
  "family": "c06",
  "category": "forest"
 },
 {
  "film": "c40-1",
  "start": 4.59,
  "end": 9.29,
  "minHold": 2.59,
  "family": "c40",
  "category": "forest"
 },
 {
  "film": "c14-1",
  "start": 0.31,
  "end": 5.17,
  "minHold": 2.6,
  "family": "c14",
  "category": "light"
 },
 {
  "film": "c45-1",
  "start": 3.66,
  "end": 8.46,
  "minHold": 2.6,
  "family": "c45",
  "category": "water"
 },
 {
  "film": "c43-2",
  "start": 3.63,
  "end": 8.53,
  "minHold": 2.6,
  "family": "c43",
  "category": "coast"
 },
 {
  "film": "c11-1",
  "start": 1.9,
  "end": 5.65,
  "minHold": 2.06,
  "family": "c11",
  "category": "detail"
 },
 {
  "film": "c20-1",
  "start": 1.5,
  "end": 6.7,
  "minHold": 2.6,
  "family": "c20",
  "category": "light"
 },
 {
  "film": "c39-1",
  "start": 2.04,
  "end": 6.44,
  "minHold": 2.42,
  "family": "c39",
  "category": "detail"
 },
 {
  "film": "c32-1",
  "start": 3.35,
  "end": 7.09,
  "minHold": 2.06,
  "family": "c32",
  "category": "detail"
 },
 {
  "film": "c15-1",
  "start": 4.02,
  "end": 9.22,
  "minHold": 2.6,
  "family": "c15",
  "category": "light"
 },
 {
  "film": "c42-1",
  "start": 1.92,
  "end": 6.32,
  "minHold": 2.42,
  "family": "c42",
  "category": "detail"
 },
 {
  "film": "c45-2",
  "start": 3.77,
  "end": 8.21,
  "minHold": 2.45,
  "family": "c45",
  "category": "water"
 },
 {
  "film": "c25-1",
  "start": 1.92,
  "end": 6.32,
  "minHold": 2.42,
  "family": "c25",
  "category": "forest"
 },
 {
  "film": "c43-3",
  "start": 3.93,
  "end": 8.83,
  "minHold": 2.6,
  "family": "c43",
  "category": "coast"
 },
 {
  "film": "c18-1",
  "start": 2.92,
  "end": 6.98,
  "minHold": 2.23,
  "family": "c18",
  "category": "forest"
 },
 {
  "film": "c47-1",
  "start": 0.04,
  "end": 2.39,
  "minHold": 1.65,
  "family": "c47",
  "category": "light"
 },
 {
  "film": "c41-1",
  "start": 4.29,
  "end": 8.99,
  "minHold": 2.59,
  "family": "c41",
  "category": "forest"
 }
];
