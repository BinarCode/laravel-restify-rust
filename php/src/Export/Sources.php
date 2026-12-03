<?php

namespace BinarCode\RestifyRustMigrate\Export;

use BackedEnum;
use Binaryk\LaravelRestify\Restify;
use Closure;
use PhpToken;
use ReflectionClass;
use ReflectionFunction;
use ReflectionFunctionAbstract;
use ReflectionMethod;
use ReflectionParameter;
use ReflectionProperty;
use UnitEnum;

/**
 * Quotes PHP code for the manifest, and turns PHP values into JSON without running any user code.
 *
 * Every closure and method the manifest mentions is stored once, in `sources`, under an id of the form
 * `path:start-end`. The rest of the manifest refers to it by that id. A span is whole lines: PHP reflection gives
 * the first and last line of a function, not columns, so a one-line arrow function is quoted with its line.
 *
 * Paths are relative to the project root (the application's base path), so a manifest holds no absolute path. Only
 * the application's own files are quoted; a closure or method from vendor code has no span.
 */
final class Sources
{
    /**
     * @var array<string, array{file: string, start: int, end: int, code: string}>
     */
    private array $spans = [];

    /**
     * @var array<string, list<string>>
     */
    private array $lines = [];

    private readonly string $root;

    private readonly string $package;

    public function __construct(string $root)
    {
        $this->root = rtrim($root, DIRECTORY_SEPARATOR).DIRECTORY_SEPARATOR;
        $this->package = dirname((string) (new ReflectionClass(Restify::class))->getFileName()).DIRECTORY_SEPARATOR;
    }

    /**
     * Whether a file is the application's own code: inside the root, outside `vendor/` and outside this package.
     */
    public function isAppFile(string|false $file): bool
    {
        return is_string($file)
            && str_starts_with($file, $this->root)
            && ! str_starts_with($file, $this->root.'vendor'.DIRECTORY_SEPARATOR)
            && ! str_starts_with($file, $this->package);
    }

    /**
     * The path of an application file relative to the root, or null for any other file (the framework, vendor
     * packages, this package): their code is not the application's to translate, and their location depends on the
     * machine.
     */
    public function relative(string|false $file): ?string
    {
        if (! $this->isAppFile($file)) {
            return null;
        }

        return str_replace(DIRECTORY_SEPARATOR, '/', substr((string) $file, strlen($this->root)));
    }

    /**
     * The text with every mention of the root removed, so an error message holds no absolute path.
     */
    public function withoutRoot(string $text): string
    {
        return str_replace($this->root, '', $text);
    }

    /**
     * Stores the span of a function or method and returns its id. Null when it is not in an application file.
     */
    public function span(ReflectionFunctionAbstract $function): ?string
    {
        $file = $function->getFileName();
        $path = $this->relative($file);
        $start = $function->getStartLine();
        $end = $function->getEndLine();

        if (! is_string($file) || $path === null || $start === false || $end === false) {
            return null;
        }

        $id = "{$path}:{$start}-{$end}";

        $this->spans[$id] ??= [
            'file' => $path,
            'start' => $start,
            'end' => $end,
            'code' => implode('', array_slice($this->linesOf($file), $start - 1, $end - $start + 1)),
        ];

        return $id;
    }

    /**
     * The methods of a class that the application wrote, each with its span, sorted by name.
     *
     * A method counts when its body is in an application file, which includes methods of traits the application wrote.
     *
     * @param  class-string|object  $class
     * @param  class-string|null  $base  Marks the methods that override one of this class.
     * @return list<array{name: string, static: bool, overrides: bool, parameters: int, source: string|null, trivial: string|null}>
     */
    public function appMethods(string|object $class, ?string $base = null): array
    {
        $methods = [];

        foreach ((new ReflectionClass($class))->getMethods() as $method) {
            if (! $this->isAppFile($method->getFileName())) {
                continue;
            }

            $methods[$method->getName()] = [
                'name' => $method->getName(),
                'static' => $method->isStatic(),
                'overrides' => $base !== null && method_exists($base, $method->getName()),
                'parameters' => $method->getNumberOfParameters(),
                'source' => $this->span($method),
                'trivial' => $this->trivial($method),
            ];
        }

        ksort($methods);

        return array_values($methods);
    }

    /**
     * What a method's body does when it is one of the bodies the generators leave, such as `restify:repository`'s
     * `indexQuery` that only returns its query, or null for any other body.
     *
     * - `returns_argument`: only returns one of its parameters, as `return $query;`.
     * - `returns_true`, `returns_false`: only `return true;` or `return false;`.
     * - `calls_parent`: only the same method of the parent, with its own parameters: `return parent::name($a, $b);`.
     *
     * The body is read with PHP's own tokenizer, without comments and whitespace, so a comment doesn't count.
     */
    public function trivial(ReflectionMethod $method): ?string
    {
        $file = $method->getFileName();
        $start = $method->getStartLine();
        $end = $method->getEndLine();

        if (! is_string($file) || $start === false || $end === false || $method->isAbstract()) {
            return null;
        }

        $code = implode('', array_slice($this->linesOf($file), $start - 1, $end - $start + 1));
        $words = [];
        $function = false;
        $body = false;
        $depth = 0;

        foreach (PhpToken::tokenize("<?php {$code}") as $token) {
            if ($token->isIgnorable()) {
                continue;
            }

            if (! $body) {
                // The body is the first `{` after `function`, outside the parameters' parentheses.
                $function = $function || $token->is(T_FUNCTION);
                $depth += ['(' => 1, ')' => -1][$token->text] ?? 0;
                $body = $function && $depth === 0 && $token->text === '{';

                continue;
            }

            $depth += ['{' => 1, '}' => -1][$token->text] ?? 0;

            if ($depth < 0) {
                break;
            }

            $words[] = strtolower($token->text);
        }

        $parameters = array_map(
            fn (ReflectionParameter $parameter): string => '$'.strtolower($parameter->getName()),
            $method->getParameters(),
        );
        // `parent::name($a, $b);`, with the method's own parameters, in their order.
        $parent = ['parent', '::', strtolower($method->getName()), '(', ...self::commas($parameters), ')', ';'];

        if (count($words) === 3 && $words[0] === 'return' && $words[2] === ';' && in_array($words[1], $parameters, true)) {
            return 'returns_argument';
        }

        return match ($words) {
            ['return', 'true', ';'] => 'returns_true',
            ['return', 'false', ';'] => 'returns_false',
            ['return', ...$parent], $parent => 'calls_parent',
            default => null,
        };
    }

    /**
     * The items with a `,` between each two, as the tokens of an argument list.
     *
     * @param  list<string>  $items
     * @return list<string>
     */
    private static function commas(array $items): array
    {
        $tokens = [];

        foreach ($items as $index => $item) {
            if ($index > 0) {
                $tokens[] = ',';
            }

            $tokens[] = $item;
        }

        return $tokens;
    }

    /**
     * Every trait a class uses, including the traits of its parents and of its traits, sorted.
     *
     * @param  class-string|object  $class
     * @return list<string>
     */
    public static function traits(string|object $class): array
    {
        $traits = array_values(class_uses_recursive($class));
        sort($traits);

        return $traits;
    }

    /**
     * The span of one method, or null when the class has no such method.
     *
     * @param  class-string|object  $class
     */
    public function method(string|object $class, string $name): ?string
    {
        return method_exists($class, $name) ? $this->span(new ReflectionMethod($class, $name)) : null;
    }

    /**
     * An option that is either a plain value, a closure or an object, as the tagged form the schema calls `Option`.
     *
     * Closures this package wraps around a user's value (for example `hideFromIndex(fn)` stores
     * `fn () => ! $callback()`, and `description('text')` stores `fn () => $callback`) are unwrapped: the user's
     * closure is quoted with `negate: true`, and a wrapped plain value is reported as that value.
     *
     * @return array<string, mixed>|null
     */
    public function option(mixed $value): ?array
    {
        if ($value === null) {
            return null;
        }

        if ($value instanceof Closure) {
            return $this->closure($value);
        }

        if (is_object($value) && ! $value instanceof UnitEnum) {
            return ['kind' => 'object', 'class' => $value::class];
        }

        return ['kind' => 'value', 'value' => $this->value($value)];
    }

    /**
     * A switch: `true`, `false`, or the closure (or object) that decides it. `null` counts as `false`.
     *
     * @return bool|array<string, mixed>
     */
    public function toggle(mixed $value): bool|array
    {
        if ($value === null || is_scalar($value)) {
            return (bool) $value;
        }

        $option = $this->option($value);

        if (($option['kind'] ?? null) === 'value') {
            return (bool) $option['value'];
        }

        return (array) $option;
    }

    /**
     * A PHP value as JSON: scalars and arrays as they are, enums by value, closures and objects in the tagged form.
     */
    public function value(mixed $value): mixed
    {
        return match (true) {
            $value === null, is_scalar($value) => $value,
            $value instanceof BackedEnum => $value->value,
            $value instanceof UnitEnum => $value->name,
            is_array($value) => array_map(fn (mixed $item): mixed => $this->value($item), $value),
            default => $this->option($value),
        };
    }

    /**
     * Reads a property of any visibility without calling the object, or null when it is not initialized.
     *
     * @param  class-string  $declaredIn  The class or trait user that declares the property.
     */
    public static function read(object $object, string $declaredIn, string $property): mixed
    {
        if (! property_exists($declaredIn, $property)) {
            return null;
        }

        $reflection = new ReflectionProperty($declaredIn, $property);

        return $reflection->isInitialized($object) ? $reflection->getValue($object) : null;
    }

    /**
     * A map that is a JSON object even when empty: PHP encodes an empty array as `[]`.
     *
     * @param  array<array-key, mixed>  $map
     * @return array<array-key, mixed>|object
     */
    public static function object(array $map): array|object
    {
        return $map === [] ? (object) [] : $map;
    }

    /**
     * Every stored span, sorted by id.
     *
     * @return array<string, array{file: string, start: int, end: int, code: string}>
     */
    public function all(): array
    {
        ksort($this->spans);

        return $this->spans;
    }

    /**
     * @return array<string, mixed>
     */
    private function closure(Closure $closure): array
    {
        $function = new ReflectionFunction($closure);

        if (str_starts_with((string) $function->getFileName(), $this->package)) {
            $used = $function->getClosureUsedVariables();

            if (array_key_exists('callback', $used)) {
                return $used['callback'] instanceof Closure
                    ? [...$this->closure($used['callback']), 'negate' => true]
                    : $this->option($used['callback']) ?? ['kind' => 'value', 'value' => null];
            }
        }

        return ['kind' => 'closure', 'source' => $this->span($function), 'negate' => false];
    }

    /**
     * @return list<string>
     */
    private function linesOf(string $file): array
    {
        return $this->lines[$file] ??= (file($file) ?: []);
    }
}
