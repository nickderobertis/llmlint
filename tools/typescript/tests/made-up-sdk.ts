// What the driver's own test asks: one function that answers, and one that does not.
export const notesOne = async (id: string, index: number, options: object) => ({ operands: [id, index], options });

export async function notesList({ refuse }: { refuse?: boolean }) {
  throw refuse ? Object.assign(new Error("no notes"), { exitCode: 2 }) : new Error("it broke");
}
