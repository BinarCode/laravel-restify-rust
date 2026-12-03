<?php

namespace BinarCode\RestifyRustMigrate\Oracle;

use Carbon\Carbon;
use Carbon\CarbonImmutable;
use Closure;
use Composer\InstalledVersions;
use Illuminate\Contracts\Http\Kernel;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Http\Kernel as HttpKernel;
use Illuminate\Http\Request;
use Illuminate\Http\UploadedFile;
use Illuminate\Notifications\AnonymousNotifiable;
use Illuminate\Notifications\ChannelManager;
use Illuminate\Notifications\Events\NotificationSent;
use Illuminate\Notifications\Messages\MailMessage;
use Illuminate\Support\Testing\Fakes\NotificationFake;
use InvalidArgumentException;
use stdClass;
use Symfony\Component\HttpFoundation\Response;

/**
 * Records what an application answers to a scenario, as a cassette.
 *
 * A scenario is a list of HTTP requests. The recorder sends each one to the application's HTTP kernel, in order,
 * and writes down the response: the status, the `content-type` and `location` headers, and the body. The result is
 * a cassette that another implementation of the same API, such as Restify for Rust, replays to prove it answers the
 * same. The scenario and cassette formats are described in `oracle/README.md`.
 *
 * Steps of one scenario share the database, so a create followed by a list sees the new row. Everything else starts
 * fresh for each step, as it would under PHP-FPM: the kernel factory is called once per step, `$_SERVER` is put back
 * as it was before the first step, and the clock is frozen at the scenario's `now`.
 *
 * A step that uploads files sends them as `multipart/form-data`. Its `files` maps each form field to a file, by its
 * path from the scenario's folder, and its `body` holds the form's text fields. A file stored under a random name
 * gives a different answer on every recording. So a step lists in `hashed` the JSON pointers whose value holds such a
 * name, and the name only has to keep its shape (see `oracle/README.md`).
 *
 * A step that mails a link, such as a password reset or an email verification, records it in its answer's `mail`: who
 * it went to, and the link. The recorder reads both from the mail notifications the step sent: from Laravel's
 * notification fake when the application fakes notifications, as `restify:record` does, or else from the
 * notifications Laravel sends, so the mailer must deliver nothing, such as the `array` mailer. A later step uses the link
 * through a placeholder in its path or body: `{{mail:<step id>}}` is the link's path and query, and
 * `{{mail:<step id>:<name>}}` is the value of one of its query parameters, such as the reset `token`. The cassette keeps
 * the placeholder, and writes the value of a link's `token` query parameter as `{token}`: it is random, and a secret.
 *
 * A scenario's `config` sets configuration values in every step's application, such as another
 * `restify.auth.user_model`. The cassette keeps it, so a replay knows how the application was set up.
 *
 * @phpstan-type Headers array<string, string|null>
 * @phpstan-type Upload array{path: string, name: string, type?: string}
 * @phpstan-type Step array{id: string, request: array{method: string, path: string, headers: Headers, body: mixed, files?: array<string, Upload>}, volatile: list<string>, hashed?: list<string>}
 * @phpstan-type Scenario array{scenario: string, seed: string|null, now: string, headers: Headers, steps: list<Step>, directory?: string|null, config?: array<string, mixed>}
 * @phpstan-type Mail array{to: list<string>, url: string|null}
 * @phpstan-type Answer array{status: int, headers: array{content-type: string|null, location: string|null}, body: mixed, mail?: list<Mail>}
 * @phpstan-type RecordedStep array{id: string, request: array{method: string, path: string, headers: array<string, string>, body: mixed, files?: array<string, Upload>}, response: Answer, volatile: list<string>, hashed?: list<string>}
 * @phpstan-type Cassette array{version: int, scenario: string, seed: string|null, now: string, config?: array<string, mixed>, recorded: array{restify: string|null, laravel: string, php: string}, steps: list<RecordedStep>}
 */
final class Recorder
{
    /** The version of the cassette format this recorder writes. */
    public const VERSION = 1;

    /** The instant the clock is frozen at when a scenario names none. */
    public const DEFAULT_NOW = '2026-01-15T10:00:00Z';

    /**
     * `$kernel` returns the kernel that serves the next step. Return a new application's kernel each time to give
     * every step a fresh application.
     *
     * `$sendHeaders`, when given, changes a step's headers just before the step is sent, without changing what the
     * cassette records. `restify:record` uses it to send a real token where the scenario has a placeholder such as
     * `Bearer {{token:ada@example.com}}`, so no token is ever written down.
     *
     * @param  Closure(): Kernel  $kernel
     * @param  (Closure(array<string, string>): array<string, string>)|null  $sendHeaders
     */
    public function __construct(private readonly Closure $kernel, private readonly ?Closure $sendHeaders = null) {}

    /**
     * Sends every step of the scenario and returns the cassette.
     *
     * @param  Scenario  $scenario  A scenario read with {@see Recorder::scenario()}.
     * @return Cassette
     */
    public function record(array $scenario): array
    {
        $server = $_SERVER;
        $steps = [];
        /** @var array<string, string> $links The link each step mailed, by step id. */
        $links = [];

        Carbon::setTestNow($scenario['now']);
        CarbonImmutable::setTestNow($scenario['now']);

        try {
            foreach ($scenario['steps'] as $step) {
                $request = $step['request'];
                $request['headers'] = $this->headers($scenario['headers'], $request['headers']);

                $sent = ['path' => self::withLinks($request['path'], $links), 'body' => self::withLinks($request['body'], $links)] + $request;
                if ($this->sendHeaders !== null) {
                    $sent['headers'] = ($this->sendHeaders)($request['headers']);
                }

                [$response, $mailed] = $this->send($sent, $scenario['directory'] ?? null);
                if ($mailed !== []) {
                    $links[$step['id']] = $mailed[0]['url'] ?? '';
                    $response['mail'] = array_map(fn (array $mail): array => ['to' => $mail['to'], 'url' => self::withoutToken($mail['url'])], $mailed);
                }

                $steps[] = [
                    'id' => $step['id'],
                    'request' => $request,
                    'response' => $response,
                    'volatile' => $step['volatile'],
                ] + (isset($step['hashed']) ? ['hashed' => $step['hashed']] : []);

                $_SERVER = $server;
            }
        } finally {
            $_SERVER = $server;
            Carbon::setTestNow();
            CarbonImmutable::setTestNow();
        }

        return [
            'version' => self::VERSION,
            'scenario' => $scenario['scenario'],
            'seed' => $scenario['seed'],
            'now' => $scenario['now'],
        ] + (($scenario['config'] ?? []) === [] ? [] : ['config' => $scenario['config']]) + [
            'recorded' => [
                'restify' => InstalledVersions::getPrettyVersion('binaryk/laravel-restify'),
                'laravel' => Application::VERSION,
                'php' => PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION,
            ],
            'steps' => $steps,
        ];
    }

    /**
     * Reads a scenario file and checks its shape.
     *
     * Request bodies keep JSON objects as objects, so `{}` is sent as `{}`, not as `[]`. `$directory` is the scenario
     * file's folder: the paths of the files a step uploads start there.
     *
     * @return Scenario
     *
     * @throws InvalidArgumentException When the JSON is not a scenario.
     */
    public static function scenario(string $json, ?string $directory = null): array
    {
        $scenario = self::object(json_decode($json, flags: JSON_THROW_ON_ERROR), 'The scenario');

        $steps = $scenario->steps ?? null;
        if (! is_array($steps)) {
            throw new InvalidArgumentException('A scenario needs a "steps" list.');
        }

        return [
            'scenario' => self::string($scenario, 'scenario'),
            'seed' => isset($scenario->seed) ? self::string($scenario, 'seed') : null,
            'now' => isset($scenario->now) ? self::string($scenario, 'now') : self::DEFAULT_NOW,
            'headers' => self::headerList($scenario->headers ?? new stdClass, 'The scenario'),
            'steps' => array_values(array_map(self::step(...), $steps)),
            'directory' => $directory,
            'config' => (array) self::object($scenario->config ?? new stdClass, 'The config of a scenario'),
        ];
    }

    /**
     * The text with each file name Laravel made up replaced by `{hash}`, keeping its extension, as replay compares the
     * values a step lists in `hashed`. Laravel names a stored upload with 40 random letters and digits
     * (`UploadedFile::hashName`), such as `documents/3fQ…9a.pdf`, which becomes `documents/{hash}.pdf`.
     */
    public static function withoutHashedNames(string $text): string
    {
        return (string) preg_replace('~(?<=^|/)[A-Za-z0-9]{40}(?=\.|$)~', '{hash}', $text);
    }

    /**
     * The value with each `{{mail:<step id>}}` and `{{mail:<step id>:<name>}}` in its strings replaced by the link that
     * step mailed: its path and query, or the value of its query parameter `<name>`.
     *
     * @param  array<string, string>  $links  The link each step mailed, by step id.
     *
     * @throws InvalidArgumentException When a placeholder names a step that mailed no link before.
     */
    public static function withLinks(mixed $value, array $links): mixed
    {
        if ($value instanceof stdClass) {
            $copy = new stdClass;
            foreach (get_object_vars($value) as $key => $item) {
                $copy->{$key} = self::withLinks($item, $links);
            }

            return $copy;
        }

        if (is_array($value)) {
            return array_map(fn (mixed $item): mixed => self::withLinks($item, $links), $value);
        }

        if (! is_string($value)) {
            return $value;
        }

        return (string) preg_replace_callback('/\{\{mail:([^:}]+)(?::([^}]+))?\}\}/', function (array $match) use ($links): string {
            $link = $links[$match[1]] ?? throw new InvalidArgumentException("{$match[0]} names step [{$match[1]}], which mailed no link before it.");
            $parts = parse_url($link);

            if (($match[2] ?? '') === '') {
                return ($parts['path'] ?? '/').(isset($parts['query']) ? '?'.$parts['query'] : '');
            }

            parse_str($parts['query'] ?? '', $query);

            return is_string($query[$match[2]] ?? null) ? $query[$match[2]] : '';
        }, $value);
    }

    /**
     * The link with the value of its `token` query parameter written as `{token}`, as a cassette keeps a mailed link:
     * the token is random and a secret, and a later step uses it through a placeholder.
     */
    public static function withoutToken(?string $url): ?string
    {
        return $url === null ? null : (string) preg_replace('/([?&]token=)[^&#]*/', '$1{token}', $url);
    }

    /**
     * Writes a cassette as the JSON file that is committed: pretty-printed, slashes and Unicode unescaped, and a float
     * such as `1.0` kept apart from the integer `1`.
     *
     * @param  array<string, mixed>  $cassette
     */
    public static function encode(array $cassette): string
    {
        return json_encode(
            $cassette,
            JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR,
        )."\n";
    }

    /**
     * @return Step
     */
    private static function step(mixed $step): array
    {
        $step = self::object($step, 'A step');
        $id = self::string($step, 'id');
        $request = self::object($step->request ?? null, "The request of step [{$id}]");

        $volatile = [];
        foreach ((array) ($step->volatile ?? []) as $pointer) {
            if (! is_string($pointer)) {
                throw new InvalidArgumentException("The volatile list of step [{$id}] must hold JSON pointers.");
            }

            $volatile[] = $pointer;
        }

        $files = isset($request->files) ? self::uploads($request->files, $id) : [];
        if ($files !== [] && ! ($request->body ?? new stdClass) instanceof stdClass) {
            throw new InvalidArgumentException("The body of step [{$id}] must be an object of text fields, because the step uploads files.");
        }

        return [
            'id' => $id,
            'request' => [
                'method' => strtoupper(self::string($request, 'method')),
                'path' => self::string($request, 'path'),
                'headers' => self::headerList($request->headers ?? new stdClass, "The request of step [{$id}]"),
                'body' => $request->body ?? null,
            ] + ($files === [] ? [] : ['files' => $files]),
            'volatile' => $volatile,
        ] + (isset($step->hashed) ? ['hashed' => self::pointers($step->hashed, $id)] : []);
    }

    /**
     * The files a step uploads, by form field: each one's path from the scenario's folder, the file name the client
     * sends, and, when given, the content type the client sends.
     *
     * @return array<string, Upload>
     */
    private static function uploads(mixed $files, string $id): array
    {
        $uploads = [];

        foreach ((array) self::object($files, "The files of step [{$id}]") as $field => $file) {
            $file = self::object($file, "The file [{$field}] of step [{$id}]");

            $uploads[(string) $field] = [
                'path' => self::string($file, 'path'),
                'name' => self::string($file, 'name'),
            ] + (isset($file->type) ? ['type' => self::string($file, 'type')] : []);
        }

        return $uploads;
    }

    /**
     * @return list<string>
     */
    private static function pointers(mixed $pointers, string $id): array
    {
        if (! is_array($pointers) || array_filter($pointers, fn (mixed $pointer): bool => ! is_string($pointer)) !== []) {
            throw new InvalidArgumentException("The hashed list of step [{$id}] must hold JSON pointers.");
        }

        return array_values($pointers);
    }

    /**
     * The scenario's default headers merged under the step's, with lowercase names and sorted. A step removes a
     * default header by setting it to null.
     *
     * @param  Headers  $defaults
     * @param  Headers  $headers
     * @return array<string, string>
     */
    private function headers(array $defaults, array $headers): array
    {
        $merged = array_filter(
            array_change_key_case(array_merge($defaults, $headers)),
            fn (?string $value): bool => $value !== null,
        );

        ksort($merged);

        return $merged;
    }

    /**
     * @param  array{method: string, path: string, headers: array<string, string>, body: mixed, files?: array<string, Upload>}  $request
     * @return array{0: Answer, 1: list<Mail>} The answer, and the mail notifications the step sent.
     */
    private function send(array $request, ?string $directory): array
    {
        $kernel = ($this->kernel)();

        $mailed = [];
        if ($kernel instanceof HttpKernel) {
            $kernel->getApplication()->make('events')->listen(NotificationSent::class, function (NotificationSent $sent) use (&$mailed): void {
                if ($sent->channel === 'mail') {
                    $mailed[] = self::mail($sent->notifiable, $sent->notification);
                }
            });
        }

        $server = [];
        foreach ($request['headers'] as $name => $value) {
            $key = strtoupper(str_replace('-', '_', $name));
            $server[in_array($key, ['CONTENT_TYPE', 'CONTENT_LENGTH'], true) ? $key : 'HTTP_'.$key] = $value;
        }

        if (isset($request['files'])) {
            // As PHP parses a multipart body: the text fields become input and the files uploads, whatever the method.
            $server['CONTENT_TYPE'] ??= 'multipart/form-data';
            $httpRequest = Request::create(
                $request['path'],
                $request['method'],
                (array) ($request['body'] ?? []),
                files: array_map(fn (array $file): UploadedFile => $this->upload($file, $directory), $request['files']),
                server: $server,
            );
        } else {
            $content = null;
            if ($request['body'] !== null) {
                $content = json_encode($request['body'], JSON_THROW_ON_ERROR);
                $server['CONTENT_TYPE'] ??= 'application/json';
            }

            $httpRequest = Request::create($request['path'], $request['method'], server: $server, content: $content);
        }

        $response = $kernel->handle($httpRequest);
        $kernel->terminate($httpRequest, $response);

        if ($kernel instanceof HttpKernel) {
            $mailed = [...$mailed, ...self::faked($kernel->getApplication()->make(ChannelManager::class))];
        }

        return [[
            'status' => $response->getStatusCode(),
            'headers' => [
                'content-type' => $response->headers->get('content-type'),
                'location' => $response->headers->get('location'),
            ],
            'body' => $this->body($response),
        ], $mailed];
    }

    /**
     * Who a mail notification went to, and the link of its button (`MailMessage::action()`), or null when it has none.
     *
     * @return Mail
     */
    private static function mail(object $notifiable, object $notification): array
    {
        $to = $notifiable instanceof AnonymousNotifiable
            ? $notifiable->routes['mail'] ?? []
            : $notifiable->routeNotificationFor('mail', $notification);

        // An address is a value, or a key with the recipient's name as its value.
        $addresses = [];
        foreach ((array) $to as $key => $address) {
            $addresses[] = (string) (is_string($key) ? $key : $address);
        }

        $message = method_exists($notification, 'toMail') ? $notification->toMail($notifiable) : null;

        return [
            'to' => $addresses,
            'url' => $message instanceof MailMessage ? $message->actionUrl : null,
        ];
    }

    /**
     * The mail notifications a step sent to Laravel's notification fake, when the application fakes notifications.
     * Each step has a fresh application, and so a fresh fake.
     *
     * @return list<Mail>
     */
    private static function faked(mixed $notifications): array
    {
        if (! $notifications instanceof NotificationFake) {
            return [];
        }

        $mailed = [];
        foreach ($notifications->sentNotifications() as $byKey) {
            foreach ($byKey as $byClass) {
                foreach ($byClass as $sent) {
                    foreach ($sent as $record) {
                        if (in_array('mail', $record['channels'], true)) {
                            $mailed[] = self::mail($record['notifiable'], $record['notification']);
                        }
                    }
                }
            }
        }

        return $mailed;
    }

    /**
     * A copy of a scenario's file, sent as an upload, so the application may move the upload without touching the
     * scenario's own file. The copy is deleted when the PHP process ends.
     *
     * @param  Upload  $file
     */
    private function upload(array $file, ?string $directory): UploadedFile
    {
        if ($directory === null) {
            throw new InvalidArgumentException('A step uploads files, so read its scenario with Recorder::scenario($json, $directory), the scenario file\'s folder.');
        }

        $source = "{$directory}/{$file['path']}";
        if (! is_file($source)) {
            throw new InvalidArgumentException("The file [{$file['path']}] is not in [{$directory}].");
        }

        $copy = (string) tempnam(sys_get_temp_dir(), 'restify-upload-');
        copy($source, $copy);
        register_shutdown_function(fn () => @unlink($copy));

        return new UploadedFile($copy, $file['name'], $file['type'] ?? null, null, true);
    }

    /**
     * The body as JSON when it is JSON, as a string when it is not, and null when it is empty. JSON objects stay
     * objects, so an empty object and an empty array are told apart.
     */
    private function body(Response $response): mixed
    {
        $content = (string) $response->getContent();

        if ($content === '') {
            return null;
        }

        $decoded = json_decode($content);

        return json_last_error() === JSON_ERROR_NONE ? $decoded : $content;
    }

    private static function object(mixed $value, string $what): stdClass
    {
        if (! $value instanceof stdClass) {
            throw new InvalidArgumentException("{$what} must be a JSON object.");
        }

        return $value;
    }

    private static function string(stdClass $object, string $key): string
    {
        $value = $object->{$key} ?? null;

        if (! is_string($value)) {
            throw new InvalidArgumentException("The \"{$key}\" of a scenario must be a string.");
        }

        return $value;
    }

    /**
     * @return Headers
     */
    private static function headerList(mixed $headers, string $owner): array
    {
        $list = [];

        foreach ((array) self::object($headers, "The headers of {$owner}") as $name => $value) {
            if (! is_string($value) && $value !== null) {
                throw new InvalidArgumentException("{$owner} has a header [{$name}] that is not a string or null.");
            }

            $list[(string) $name] = $value;
        }

        return $list;
    }
}
