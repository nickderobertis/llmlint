import { Fragment, type ReactNode, useMemo } from "react";
import { cx } from "./ui.tsx";

/** One column of a {@link Table}. */
export interface Column<Row> {
  key: string;
  /** Its heading; a quiet one is read to a screen reader alone. */
  title: string;
  quiet?: boolean;
  cell: (row: Row) => ReactNode;
}

/** Rows in columns, which the stylesheet lays out as blocks where the width does not hold them. */
export function Table<Row>({
  name,
  label,
  columns,
  rows,
  rowKey,
  rowClass,
  busy,
  after,
}: {
  /** What the stylesheet knows it by, as `data-table`. */
  name: string;
  label: string;
  columns: readonly Column<Row>[];
  rows: readonly Row[];
  rowKey: (row: Row) => string;
  rowClass?: string | undefined;
  busy?: boolean | undefined;
  /** What stands under a row, across every column. */
  after?: ((row: Row) => ReactNode) | undefined;
}): ReactNode {
  return (
    <table className="llmlint-table" data-table={name} aria-label={label} aria-busy={busy || undefined}>
      <thead>
        <tr>
          {columns.map((column) => (
            <th scope="col" key={column.key} data-column={column.key}>
              {column.quiet ? <span className="llmlint-visually-hidden">{column.title}</span> : column.title}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => {
          const below = after?.(row);
          return (
            <Fragment key={rowKey(row)}>
              <Cells row={row} columns={columns} rowClass={rowClass} />
              {below ? (
                <tr className="llmlint-table-after">
                  <td colSpan={columns.length}>{below}</td>
                </tr>
              ) : null}
            </Fragment>
          );
        })}
      </tbody>
    </table>
  );
}

/**
 * One row, drawn again only for another row, other columns or another class: a list redrawn whole
 * for each letter typed into its search holds up the letter and the question after it.
 */
function Cells<Row>({
  row,
  columns,
  rowClass,
}: {
  row: Row;
  columns: readonly Column<Row>[];
  rowClass: string | undefined;
}): ReactNode {
  return useMemo(
    () => (
      <tr className={cx("llmlint-table-row", rowClass)}>
        {columns.map((column) => (
          <td key={column.key} data-column={column.key}>
            {column.cell(row)}
          </td>
        ))}
      </tr>
    ),
    [row, columns, rowClass],
  );
}
