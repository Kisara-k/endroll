// The day another screen asks the Time view to show. TimeView reads it when it mounts.
let day: number | null = null;

export const requestDay = (next: number) => {
  day = next;
};
export const requestedDay = () => day;
export const clearRequestedDay = () => {
  day = null;
};
