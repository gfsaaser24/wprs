//! Port of all 47 `wp-includes/php-ai-client/` contract and PSR interfaces (182 symbols):
//! - 28 `WordPress\AiClient\*\Contracts\*Interface` contracts
//! - 19 `WordPress\AiClientDependencies\Psr\*\*Interface` PSR-7/14/16/18 interfaces

/// Method signature entry for a PHP interface contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContractMethod {
    pub name: &'static str,
    pub is_static: bool,
    pub required_params: usize,
    pub total_params: usize,
}

/// Interface contract specification mirroring PHP reflection metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContractSpec {
    pub fqcn: &'static str,
    pub source: &'static str,
    pub parents: &'static [&'static str],
    pub methods: &'static [ContractMethod],
}

/// All 47 interface contracts in `wp-includes/php-ai-client/`.
pub const ALL_CONTRACTS: &[ContractSpec] = &[
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Common\\Contracts\\AiClientExceptionInterface",
        source: "wp-includes/php-ai-client/src/Common/Contracts/AiClientExceptionInterface.php",
        parents: &["Stringable", "Throwable"],
        methods: &[],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Common\\Contracts\\CachesDataInterface",
        source: "wp-includes/php-ai-client/src/Common/Contracts/CachesDataInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "invalidateCaches",
            is_static: false,
            required_params: 0,
            total_params: 0,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Common\\Contracts\\WithArrayTransformationInterface",
        source: "wp-includes/php-ai-client/src/Common/Contracts/WithArrayTransformationInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "fromArray",
                is_static: true,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "isArrayShape",
                is_static: true,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "toArray",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Common\\Contracts\\WithJsonSchemaInterface",
        source: "wp-includes/php-ai-client/src/Common/Contracts/WithJsonSchemaInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "getJsonSchema",
            is_static: true,
            required_params: 0,
            total_params: 0,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Operations\\Contracts\\OperationInterface",
        source: "wp-includes/php-ai-client/src/Operations/Contracts/OperationInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "getId",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getState",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\Contracts\\ApiBasedModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/ApiBasedImplementation/Contracts/ApiBasedModelInterface.php",
        parents: &["WordPress\\AiClient\\Providers\\Models\\Contracts\\ModelInterface"],
        methods: &[
            ContractMethod {
                name: "getRequestOptions",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "setRequestOptions",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Contracts\\ModelMetadataDirectoryInterface",
        source: "wp-includes/php-ai-client/src/Providers/Contracts/ModelMetadataDirectoryInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "getModelMetadata",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "hasModelMetadata",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "listModelMetadata",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Contracts\\ProviderAvailabilityInterface",
        source: "wp-includes/php-ai-client/src/Providers/Contracts/ProviderAvailabilityInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "isConfigured",
            is_static: false,
            required_params: 0,
            total_params: 0,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Contracts\\ProviderInterface",
        source: "wp-includes/php-ai-client/src/Providers/Contracts/ProviderInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "availability",
                is_static: true,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "metadata",
                is_static: true,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "model",
                is_static: true,
                required_params: 1,
                total_params: 2,
            },
            ContractMethod {
                name: "modelMetadataDirectory",
                is_static: true,
                required_params: 0,
                total_params: 0,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Contracts\\ProviderOperationsHandlerInterface",
        source: "wp-includes/php-ai-client/src/Providers/Contracts/ProviderOperationsHandlerInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "getOperation",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Contracts\\ProviderWithOperationsHandlerInterface",
        source: "wp-includes/php-ai-client/src/Providers/Contracts/ProviderWithOperationsHandlerInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "operationsHandler",
            is_static: true,
            required_params: 0,
            total_params: 0,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Http\\Contracts\\ClientWithOptionsInterface",
        source: "wp-includes/php-ai-client/src/Providers/Http/Contracts/ClientWithOptionsInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "sendRequestWithOptions",
            is_static: false,
            required_params: 2,
            total_params: 2,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Http\\Contracts\\HttpTransporterInterface",
        source: "wp-includes/php-ai-client/src/Providers/Http/Contracts/HttpTransporterInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "send",
            is_static: false,
            required_params: 1,
            total_params: 2,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Http\\Contracts\\RequestAuthenticationInterface",
        source: "wp-includes/php-ai-client/src/Providers/Http/Contracts/RequestAuthenticationInterface.php",
        parents: &["WordPress\\AiClient\\Common\\Contracts\\WithJsonSchemaInterface"],
        methods: &[ContractMethod {
            name: "authenticateRequest",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Http\\Contracts\\WithHttpTransporterInterface",
        source: "wp-includes/php-ai-client/src/Providers/Http/Contracts/WithHttpTransporterInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "getHttpTransporter",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "setHttpTransporter",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Http\\Contracts\\WithRequestAuthenticationInterface",
        source: "wp-includes/php-ai-client/src/Providers/Http/Contracts/WithRequestAuthenticationInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "getRequestAuthentication",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "setRequestAuthentication",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\Contracts\\ModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/Contracts/ModelInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "getConfig",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "metadata",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "providerMetadata",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "setConfig",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\ImageGeneration\\Contracts\\ImageGenerationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/ImageGeneration/Contracts/ImageGenerationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "generateImageResult",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\ImageGeneration\\Contracts\\ImageGenerationOperationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/ImageGeneration/Contracts/ImageGenerationOperationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "generateImageOperation",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\SpeechGeneration\\Contracts\\SpeechGenerationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/SpeechGeneration/Contracts/SpeechGenerationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "generateSpeechResult",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\SpeechGeneration\\Contracts\\SpeechGenerationOperationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/SpeechGeneration/Contracts/SpeechGenerationOperationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "generateSpeechOperation",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\TextGeneration\\Contracts\\TextGenerationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/TextGeneration/Contracts/TextGenerationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "generateTextResult",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\TextGeneration\\Contracts\\TextGenerationOperationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/TextGeneration/Contracts/TextGenerationOperationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "generateTextOperation",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\TextToSpeechConversion\\Contracts\\TextToSpeechConversionModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/TextToSpeechConversion/Contracts/TextToSpeechConversionModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "convertTextToSpeechResult",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\TextToSpeechConversion\\Contracts\\TextToSpeechConversionOperationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/TextToSpeechConversion/Contracts/TextToSpeechConversionOperationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "convertTextToSpeechOperation",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\VideoGeneration\\Contracts\\VideoGenerationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/VideoGeneration/Contracts/VideoGenerationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "generateVideoResult",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Providers\\Models\\VideoGeneration\\Contracts\\VideoGenerationOperationModelInterface",
        source: "wp-includes/php-ai-client/src/Providers/Models/VideoGeneration/Contracts/VideoGenerationOperationModelInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "generateVideoOperation",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClient\\Results\\Contracts\\ResultInterface",
        source: "wp-includes/php-ai-client/src/Results/Contracts/ResultInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "getAdditionalData",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getId",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getModelMetadata",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getProviderMetadata",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getTokenUsage",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\EventDispatcher\\EventDispatcherInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/EventDispatcher/EventDispatcherInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "dispatch",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientExceptionInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Client/ClientExceptionInterface.php",
        parents: &["Stringable", "Throwable"],
        methods: &[],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Client/ClientInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "sendRequest",
            is_static: false,
            required_params: 1,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\NetworkExceptionInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Client/NetworkExceptionInterface.php",
        parents: &[
            "Stringable",
            "Throwable",
            "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientExceptionInterface",
        ],
        methods: &[ContractMethod {
            name: "getRequest",
            is_static: false,
            required_params: 0,
            total_params: 0,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\RequestExceptionInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Client/RequestExceptionInterface.php",
        parents: &[
            "Stringable",
            "Throwable",
            "WordPress\\AiClientDependencies\\Psr\\Http\\Client\\ClientExceptionInterface",
        ],
        methods: &[ContractMethod {
            name: "getRequest",
            is_static: false,
            required_params: 0,
            total_params: 0,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\MessageInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/MessageInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "getBody",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getHeader",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "getHeaderLine",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "getHeaders",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getProtocolVersion",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "hasHeader",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withAddedHeader",
                is_static: false,
                required_params: 2,
                total_params: 2,
            },
            ContractMethod {
                name: "withBody",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withHeader",
                is_static: false,
                required_params: 2,
                total_params: 2,
            },
            ContractMethod {
                name: "withProtocolVersion",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withoutHeader",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestFactoryInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/RequestFactoryInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "createRequest",
            is_static: false,
            required_params: 2,
            total_params: 2,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/RequestInterface.php",
        parents: &["WordPress\\AiClientDependencies\\Psr\\Http\\Message\\MessageInterface"],
        methods: &[
            ContractMethod {
                name: "getMethod",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getRequestTarget",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getUri",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "withMethod",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withRequestTarget",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withUri",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseFactoryInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/ResponseFactoryInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "createResponse",
            is_static: false,
            required_params: 0,
            total_params: 2,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/ResponseInterface.php",
        parents: &["WordPress\\AiClientDependencies\\Psr\\Http\\Message\\MessageInterface"],
        methods: &[
            ContractMethod {
                name: "getReasonPhrase",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getStatusCode",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "withStatus",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestFactoryInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/ServerRequestFactoryInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "createServerRequest",
            is_static: false,
            required_params: 2,
            total_params: 3,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/ServerRequestInterface.php",
        parents: &[
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\MessageInterface",
            "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestInterface",
        ],
        methods: &[
            ContractMethod {
                name: "getAttribute",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
            ContractMethod {
                name: "getAttributes",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getCookieParams",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getParsedBody",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getQueryParams",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getServerParams",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getUploadedFiles",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "withAttribute",
                is_static: false,
                required_params: 2,
                total_params: 2,
            },
            ContractMethod {
                name: "withCookieParams",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withParsedBody",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withQueryParams",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withUploadedFiles",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withoutAttribute",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamFactoryInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/StreamFactoryInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "createStream",
                is_static: false,
                required_params: 0,
                total_params: 1,
            },
            ContractMethod {
                name: "createStreamFromFile",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
            ContractMethod {
                name: "createStreamFromResource",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/StreamInterface.php",
        parents: &["Stringable"],
        methods: &[
            ContractMethod {
                name: "__toString",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "close",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "detach",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "eof",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getContents",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getMetadata",
                is_static: false,
                required_params: 0,
                total_params: 1,
            },
            ContractMethod {
                name: "getSize",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "isReadable",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "isSeekable",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "isWritable",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "read",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "rewind",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "seek",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
            ContractMethod {
                name: "tell",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "write",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileFactoryInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/UploadedFileFactoryInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "createUploadedFile",
            is_static: false,
            required_params: 1,
            total_params: 5,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/UploadedFileInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "getClientFilename",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getClientMediaType",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getError",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getSize",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getStream",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "moveTo",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriFactoryInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/UriFactoryInterface.php",
        parents: &[],
        methods: &[ContractMethod {
            name: "createUri",
            is_static: false,
            required_params: 0,
            total_params: 1,
        }],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/Http/Message/UriInterface.php",
        parents: &["Stringable"],
        methods: &[
            ContractMethod {
                name: "__toString",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getAuthority",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getFragment",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getHost",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getPath",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getPort",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getQuery",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getScheme",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "getUserInfo",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "withFragment",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withHost",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withPath",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withPort",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withQuery",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withScheme",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "withUserInfo",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
        ],
    },
    ContractSpec {
        fqcn: "WordPress\\AiClientDependencies\\Psr\\SimpleCache\\CacheInterface",
        source: "wp-includes/php-ai-client/third-party/Psr/SimpleCache/CacheInterface.php",
        parents: &[],
        methods: &[
            ContractMethod {
                name: "clear",
                is_static: false,
                required_params: 0,
                total_params: 0,
            },
            ContractMethod {
                name: "delete",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "deleteMultiple",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "get",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
            ContractMethod {
                name: "getMultiple",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
            ContractMethod {
                name: "has",
                is_static: false,
                required_params: 1,
                total_params: 1,
            },
            ContractMethod {
                name: "set",
                is_static: false,
                required_params: 2,
                total_params: 3,
            },
            ContractMethod {
                name: "setMultiple",
                is_static: false,
                required_params: 1,
                total_params: 2,
            },
        ],
    },
];

/// Concrete ported classes implementing key contract interfaces.
pub const CONFORMANCE_CHECKS: &[(&str, &str)] = &[
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Request",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Request",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\MessageInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Response",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\ServerRequest",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Stream",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\UploadedFile",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Uri",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\RequestFactoryInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ResponseFactoryInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\ServerRequestFactoryInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\StreamFactoryInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UploadedFileFactoryInterface",
    ),
    (
        "WordPress\\AiClientDependencies\\Nyholm\\Psr7\\Factory\\Psr17Factory",
        "WordPress\\AiClientDependencies\\Psr\\Http\\Message\\UriFactoryInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\Http\\HttpTransporter",
        "WordPress\\AiClient\\Providers\\Http\\Contracts\\HttpTransporterInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\Http\\DTO\\ApiKeyRequestAuthentication",
        "WordPress\\AiClient\\Providers\\Http\\Contracts\\RequestAuthenticationInterface",
    ),
    (
        "WordPress\\AiClient\\Results\\DTO\\GenerativeAiResult",
        "WordPress\\AiClient\\Results\\Contracts\\ResultInterface",
    ),
    (
        "WordPress\\AiClient\\Results\\DTO\\GenerativeAiResult",
        "WordPress\\AiClient\\Common\\Contracts\\WithArrayTransformationInterface",
    ),
    (
        "WordPress\\AiClient\\Messages\\DTO\\Message",
        "WordPress\\AiClient\\Common\\Contracts\\WithJsonSchemaInterface",
    ),
    (
        "WordPress\\AiClient\\Common\\Exception\\InvalidArgumentException",
        "WordPress\\AiClient\\Common\\Contracts\\AiClientExceptionInterface",
    ),
    (
        "WordPress\\AiClient\\Common\\Exception\\RuntimeException",
        "WordPress\\AiClient\\Common\\Contracts\\AiClientExceptionInterface",
    ),
    (
        "WordPress\\AiClient\\Operations\\DTO\\GenerativeAiOperation",
        "WordPress\\AiClient\\Operations\\Contracts\\OperationInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\AbstractProvider",
        "WordPress\\AiClient\\Providers\\Contracts\\ProviderInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\AbstractApiBasedModel",
        "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\Contracts\\ApiBasedModelInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\AbstractApiBasedModel",
        "WordPress\\AiClient\\Providers\\Models\\Contracts\\ModelInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\AbstractApiBasedModel",
        "WordPress\\AiClient\\Providers\\Http\\Contracts\\WithHttpTransporterInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\AbstractApiBasedModel",
        "WordPress\\AiClient\\Providers\\Http\\Contracts\\WithRequestAuthenticationInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\AbstractApiBasedModelMetadataDirectory",
        "WordPress\\AiClient\\Providers\\Contracts\\ModelMetadataDirectoryInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\AbstractApiBasedModelMetadataDirectory",
        "WordPress\\AiClient\\Common\\Contracts\\CachesDataInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\ApiBasedImplementation\\GenerateTextApiBasedProviderAvailability",
        "WordPress\\AiClient\\Providers\\Contracts\\ProviderAvailabilityInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\OpenAiCompatibleImplementation\\AbstractOpenAiCompatibleTextGenerationModel",
        "WordPress\\AiClient\\Providers\\Models\\TextGeneration\\Contracts\\TextGenerationModelInterface",
    ),
    (
        "WordPress\\AiClient\\Providers\\OpenAiCompatibleImplementation\\AbstractOpenAiCompatibleImageGenerationModel",
        "WordPress\\AiClient\\Providers\\Models\\ImageGeneration\\Contracts\\ImageGenerationModelInterface",
    ),
];

/// Look up a contract specification by PHP interface FQCN.
pub fn find_contract(fqcn: &str) -> Option<&'static ContractSpec> {
    ALL_CONTRACTS.iter().find(|c| c.fqcn == fqcn)
}

/// Check whether a ported concrete class conforms to a given interface contract.
pub fn check_conformance(class_fqcn: &str, iface_fqcn: &str) -> bool {
    CONFORMANCE_CHECKS
        .iter()
        .any(|&(c, i)| c == class_fqcn && i == iface_fqcn)
}
