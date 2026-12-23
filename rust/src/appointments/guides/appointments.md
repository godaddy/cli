# Appointments

Manage appointments tenants, availability, and bookings from the terminal.

## Concepts

**Tenant**: the workspace that owns schedules, resources, services, and bookings. Most commands need a tenant id. Select one with `tenant use`, pass `--tenant-id`, or set `GDDY_APPOINTMENTS_TENANT_ID` (or `GDDY_APPOINTMENTS_TENANT_ID_<ENV>`).

**Schedule**: recurring availability for a tenant, resource, or service. Overrides temporarily open or close time ranges on a schedule.

**Resource**: a bookable person, room, or asset. Services declare which resources they need.

**Service**: what customers book, including duration and whether confirmation is automatic or manual.

**Booking**: a reserved interval. Every booking starts as `RESERVED`. Automatic services confirm from `RESERVED` to `CONFIRMED`. Manual services go `RESERVED` → `PENDING_APPROVAL` → `CONFIRMED` (or `DECLINED`).

Writes send an idempotency key automatically. Pass `--idempotency-key` when you retry the same request. Updates and deletes that require concurrency control need `--if-match` with the entity's current `etag` value, including the quotes.

This group is beta. If `gddy appointments --help` is missing, set `min_stage = "beta"` for your environment in `environments.toml` under your `gddy` config folder, then confirm with `gddy flags info appointments`.

## Select a tenant

Pick a tenant once so later commands can omit `--tenant-id`.

1. List the tenants you can access:
   ```bash
   gddy appointments tenant list
   ```
2. Select one for this environment:
   ```bash
   gddy appointments tenant use <tenant-id>
   ```
3. Confirm the selection:
   ```bash
   gddy appointments tenant current
   ```

## Configure availability

Create schedules, resources, and services before you search for slots. Bodies come from JSON files (or `-` for stdin).

1. Create a schedule:
   ```bash
   gddy appointments schedule create --input schedule.json
   ```
2. Create a resource:
   ```bash
   gddy appointments resource create --input resource.json
   ```
3. Create a service that references those resources:
   ```bash
   gddy appointments service create --input service.json
   ```
4. (_Optional_) Add a schedule override for a holiday or special hours:
   ```bash
   gddy appointments schedule overrides create --schedule-id <schedule-id> --input override.json
   ```

## Reserve and confirm a booking

Find open capacity, reserve it, then confirm or approve the booking.

1. Find open slots (request body in a JSON file):
   ```bash
   gddy appointments booking slots --input slots.json
   ```
2. Reserve capacity:
   ```bash
   gddy appointments booking reserve --input reserve.json
   ```
3. Confirm an automatic reservation, or submit then approve a manual one:
   ```bash
   gddy appointments booking confirm --booking-id <booking-id>
   gddy appointments booking submit --booking-id <booking-id>
   gddy appointments booking approve --booking-id <booking-id> --if-match '"7"'
   ```

## Related

- `gddy appointments tenant --help`
- `gddy appointments schedule --help`
- `gddy appointments resource --help`
- `gddy appointments service --help`
- `gddy appointments booking --help`
- `gddy flags info appointments`
