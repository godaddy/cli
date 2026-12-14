---
summary: Inspect and call GraphQL-backed APIs, choose the fields you get back, and read the schema
---

# Call a GraphQL API with `gddy api graphql`

Some GoDaddy APIs use GraphQL instead of OpenAPI specifications. `gddy api graphql` lets you inspect their operations, call them, choose the fields you get back, and read the schema. To use non-GraphQL APIs, go to `gddy guide api-explorer`.

## Concepts

The following terms and concepts are relevant to calling GraphQL-backed APIs:

**Wrapper operation**: the one REST operation (for example `postTaxGraphql` or `postCatalogGraphql`) through which a domain backed by GraphQL accepts a generic `{query, variables}` body. In the catalog, the domain shows up as this one operation.

**GraphQL operation**: a single GraphQL query or mutation that the wrapper operation proxies to. Each one is individually addressable by ID, for example `postTaxGraphql::query::classification`.

**SDL**: GraphQL's schema definition language, the text form of a GraphQL schema.

## Find a GraphQL operation

Every GraphQL query and mutation has an ID. You pass it to the other `gddy api graphql` commands. To find an ID:

1. List the API domains:

   ```
   gddy api domain list
   ```

2. List the operations in a domain that's backed by GraphQL, for example `taxes` or `catalog-products`:

   ```
   gddy api operation list --domain taxes
   ```

3. Find the rows whose `operationId` has two `::` in it, which are the GraphQL queries and mutations.

An operation ID has three parts: the wrapper operation, `query` or `mutation`, and the field name. For example, `postTaxGraphql::query::classification`.

To search every domain at once, run `gddy api search <keyword>`. It returns the same kind of rows.

## Inspect a GraphQL operation

GraphQL operations have their own dedicated set of commands.

- Run `graphql get` with the operation's ID to show its details:

  ```
  gddy api graphql get <operation-id>
  ```

A GraphQL operation contains:

- **Call Requirements**: what the wrapper operation needs to route and authenticate the request (for example path parameters and HTTP headers). They come from the REST endpoint that carries the query, not from GraphQL itself.
- **Arguments**: the GraphQL operation's own inputs.

## Call a GraphQL operation

The CLI builds the GraphQL query text and `variables` object for you, sends it to the wrapper operation, and reports the response or errors. By default the response selects just `{ __typename }` for an object-shaped return type (or nothing at all for a plain scalar).

- Call the operation once, and add `--select` if you want to choose the response fields:

  ```
  # Return the default fields
  gddy api graphql call postTaxGraphql::query::classification --arg storeId=<uuid> --arg x-store-id=<uuid> --arg id=<id>

  # Return the fields you choose
  gddy api graphql call postTaxGraphql::query::classification --arg storeId=<uuid> --arg x-store-id=<uuid> --arg id=<id> --select id,name,rate.percentage
  ```

Supply the call requirements and the arguments with `--arg name=value` (repeatable). `--select` takes a comma-separated list, dot-nested for fields on a nested object. Each call sends a new request, so choose the fields before you call a mutation.

The global `--dry-run` flag short-circuits a `mutation` operation the same way it does any other mutating call. A `query` operation still sends the request, since there's nothing unsafe to preview.

## Find what's selectable

`gddy api graphql get <operation-id>` lists the operation's **Return Type** and its **Return Fields**, one level deep. If a field's `Type` column is a plain scalar (for example `String`, `Int`, or `ID`), that's the whole story. If it's something else (for example `ClassificationListsConnection`), look that type up on its own, independent of any operation.

1. Look up the type, which shows the same kind of field list, or the allowed values for an enum:

   ```
   gddy api graphql type get <type-name>
   ```

2. (_Optional_) Repeat with whatever type name shows up next until you've finished identifying which paths to include in your `--select` argument.

   ```
   gddy api graphql type get <next-type-name>
   ```

For example, `edges` might be a `[SomethingEdge]`. Look up `SomethingEdge`, find its `node` field, then look up the type of `node`. Stop when the last segment of your path resolves.

## Look up a type that more than one domain defines

A GraphQL type name is only unique within its own domain's schema. Two domains can each declare an unrelated type sharing a name, for example `ReferenceValueFilter` on both `taxes` and `catalog-products`. When that happens, `type get` fails with an error that lists every domain that defines the name.

- Pick one of the listed domains with `--domain`:

  ```
  gddy api graphql type get <type-name> --domain <domain>
  ```

## Get the whole schema at once

If you want the full GraphQL specification instead of exploring each type one at a time, use the domain's wrapper operation ID (`postTaxGraphql`, `postCatalogGraphql`). Don't pass an individual query or mutation ID. `sdl get` prints the SDL as plain text, so you can save it to a file.

- Print the schema source, or save it to a file:

  ```
  # Print the schema source
  gddy api graphql sdl get postTaxGraphql

  # Save the schema source to a file
  gddy api graphql sdl get postTaxGraphql > schema.graphql
  ```

## Get the schema as JSON

Get the wrapper operation as JSON to see the whole schema at once. The result's `graphql` field has every operation and every type, with full field detail, argument detail, and descriptions: `operations` and `types`. It's the same data `api graphql get` and `api graphql type get` read from, all at once instead of one hop at a time. Use it if you want to script against the JSON shape rather than parse SDL yourself.

- Get the wrapper operation as JSON:

  ```
  gddy api operation get postTaxGraphql --output json
  ```

## Call a wrapper operation with your own query

The wrapper operation itself (`postTaxGraphql`, `postCatalogGraphql`) keeps working exactly as before under the regular REST commands, if you'd rather hand-write the GraphQL query text yourself. `api call` takes a concrete path, not an operation ID. The GraphQL commands in this guide don't change it.

1. Get the path from `fullPath` in the output of the wrapper operation:

   ```
   gddy api operation get postTaxGraphql
   ```

2. Call that path with your query as the body:

   ```
   gddy api call /v2/commerce/stores/<store-id>/tax-subgraph --body '{"query": "...", "variables": {...}}'
   ```

## Command reference

| Command | Purpose |
| --- | --- |
| `api graphql get <operation-id>` | Full detail for one GraphQL operation |
| `api graphql call <operation-id> --arg name=value` | Call a GraphQL operation |
| `api graphql type get <type-name>` | Fields or values of a named GraphQL type |
| `api graphql sdl get <operation-id>` | The actual GraphQL schema (SDL) text, verbatim |

## Related

- `gddy guide api-explorer`: find operations and call REST operations.
- `gddy guide auth`: how authentication and credential storage work.
